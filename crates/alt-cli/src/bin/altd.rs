//! `altd`: the per-repository local daemon. It holds one open [`Store`] and
//! serves commands over a Unix socket (`<alt-dir>/daemon.sock`) so each `alt`
//! invocation skips the ~21ms per-command open (mmap packs, read `map.alt`,
//! replay the op log). It is a transparent performance cache: coherence with
//! direct `alt` invocations and external git tooling is kept by refreshing the
//! store at the start of every request (the same concurrency machinery the
//! direct CLI uses — the daemon is just another reader/writer).
//!
//! Concurrency: a multi-threaded accept loop. Each connection is served
//! on a thread of its own, one that waits for a connection or a new one
//! ([`Workers`]), but the held `(Store, Repository)` is wrapped in one
//! `Mutex` ([`Held`]), so request *execution* is serialized while connection
//! accept and response write-back run concurrently (a slow request never blocks
//! accepting the next connection). The in-process `Mutex` is load-bearing:
//! `flock` does not make threads of one process mutually exclusive (the lock
//! lives on the shared open file description), so the daemon cannot lean on the
//! store's file locks to serialize its own threads — only across processes. A
//! request that panics while it runs on the store ends the daemon.
//!
//! Group commit: a write appends under the store `Mutex` but defers its
//! fsync; the slow fsync is then performed *off* the `Mutex` by a [`GroupCommit`]
//! coordinator (through independent fds, see [`StoreSink`]), so concurrent
//! commits keep appending while one fsync runs and coalesce onto it. That lifts
//! commit throughput past the one-fsync-per-commit ceiling.

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("altd is only supported on unix");
    std::process::ExitCode::from(1)
}

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    // every request allocates and frees the same few megabytes again;
    // what one large request needed is given back
    alt_os::heap::keep_freed_up_to(4 << 20, 32 << 20);
    match unix::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("altd: {e}");
            std::process::ExitCode::from(1)
        }
    }
}

#[cfg(unix)]
mod unix {
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use alt_cli::daemon::{self, Request};
    use alt_cli::execution::Execution;
    use alt_cli::group_commit::GroupCommit;
    use alt_cli::held::Held;
    use alt_cli::machine::{self, Failure};
    use alt_cli::native::{Identity, Store, StoreSink};
    use alt_cli::workers::Workers;
    use alt_repo::Repository;

    type Res<T> = Result<T, Box<dyn std::error::Error>>;

    /// The daemon's shared state: one open store + git-layer repository behind a
    /// single lock. One lock for both avoids any lock-ordering question and
    /// matches how a request uses them together (refresh both, then dispatch).
    type Shared = Arc<Held<(Store, Repository)>>;

    /// Exit when no request arrives within this window (overridable via
    /// `ALT_DAEMON_IDLE_MS`, mainly for tests).
    const DEFAULT_IDLE_MS: i32 = 10 * 60 * 1000;

    pub fn run() -> Res<()> {
        let alt_dir = std::env::args_os()
            .nth(1)
            .map(PathBuf::from)
            .ok_or("usage: altd <alt-dir>")?;
        if alt_odb::reading_past_damage() {
            return Err("altd holds its store open for writers: unset ALT_READ_PAST_DAMAGE".into());
        }
        alt_cli::native::owned::ensure_store_owned(&alt_dir)?;
        let sock_path = alt_dir.join("daemon.sock");

        let listener = bind(&sock_path)?;
        // tells clients which `altd` this is and what it declares: one
        // whose own `altd` is another build stops this daemon and starts
        // its own. A daemon that cannot tell does not serve: its clients
        // would wait for it to
        let told = alt_cli::daemon_meta::write(&alt_dir);
        told.ok_or("altd could not write its daemon.meta")?;
        // the held store serves native commands; the held repository serves
        // git-layer reads (`log`) — both opened once and refreshed per request,
        // and shared across request threads behind one Mutex
        let repo_root = alt_dir.parent().unwrap_or(&alt_dir).to_path_buf();
        // the working-tree snapshots stay in memory between requests
        alt_cli::native::hold_snapshots();
        let mut store = Store::open(alt_dir)?;
        // in-process group commit: a write appends under the per-request lock but
        // defers its fsync; `serve` coalesces the fsync in a separate, shorter
        // critical section, so N concurrent commits batch onto ~1 fsync
        store.set_defer_durability(true);
        // the group-commit coordinator's fsync handle — its own fds, so it
        // fsyncs without the store Mutex and appends overlap the fsync
        let sink = Arc::new(store.sink()?);
        let repo = Repository::discover(&repo_root)?;
        let shared: Shared = Arc::new(Held::new((store, repo)));
        let group = Arc::new(GroupCommit::new());

        let idle_ms = idle_ms();

        let mut workers = Workers::new(move |stream| {
            alt_os::stack::cover_thread();
            if let Err(e) = serve(&shared, &group, &sink, stream) {
                eprintln!("altd: request error: {e}");
            }
        });

        // serve until an idle window with no request in flight, then exit and
        // let the next client respawn us. A slow request runs on its own thread,
        // so it blocks neither accepting the next connection nor other requests'
        // I/O — only the shared store, via the Mutex inside `serve`.
        loop {
            match accept_with_timeout(&listener, idle_ms)? {
                // counted as in flight from here, in this thread, so that
                // an idle window right after cannot pass it by
                Some(stream) => workers.give(stream),
                None if workers.unserved() == 0 => break,
                None => {} // idle window elapsed but a request is still in flight
            }
        }
        // any thread still finishing its write-back ends before we tear down
        workers.finish();
        let _ = std::fs::remove_file(&sock_path);
        Ok(())
    }

    /// How long to wait for a request before exiting.
    fn idle_ms() -> i32 {
        std::env::var("ALT_DAEMON_IDLE_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_IDLE_MS)
    }

    /// Binds the listening socket, self-healing a stale socket file and bowing
    /// out if a live daemon already owns it, or one whose queue is full.
    fn bind(sock_path: &Path) -> Res<UnixListener> {
        match UnixListener::bind(sock_path) {
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {}
            bound => return Ok(bound?),
        }
        // a socket file is in the way: a live daemon, or a stale file left by a crashed one?
        match alt_os::socket::connect_at_once(sock_path) {
            Ok(_) => Err("a daemon is already running for this repository".into()),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                Err("a process listens for this repository and its queue is full".into())
            }
            Err(_) => {
                let _ = std::fs::remove_file(sock_path);
                Ok(UnixListener::bind(sock_path)?)
            }
        }
    }

    /// Blocks for the next connection up to `timeout_ms`, returning `None` on
    /// timeout. `poll` gives both full responsiveness and an idle deadline,
    /// where a blocking `accept` would give no deadline.
    fn accept_with_timeout(
        listener: &UnixListener,
        timeout_ms: i32,
    ) -> io::Result<Option<UnixStream>> {
        loop {
            let mut fds = [alt_os::sys::pollfd {
                fd: listener.as_raw_fd(),
                events: alt_os::sys::POLLIN,
                revents: 0,
            }];
            let rc = unsafe { alt_os::sys::poll(fds.as_mut_ptr(), 1, timeout_ms) };
            match rc {
                0 => return Ok(None), // timed out idle
                1.. => return listener.accept().map(|(stream, _)| Some(stream)),
                _ => {}
            }
            let e = io::Error::last_os_error();
            // a wait a signal interrupted goes on
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
    }

    /// What a request is answered when what it wrote could not be synced.
    fn not_durable(execution: &Execution, causes: String) -> daemon::Response {
        Failure::unknown(format!("durability: {causes}")).response(
            execution.parsed.json,
            execution.id.as_ref().map(|id| machine::hex(id)).as_deref(),
        )
    }

    /// Takes in what other processes wrote before a command runs on the
    /// store this daemon holds; for a command that only reads the files are
    /// left as they are.
    fn bring_up(
        store: &mut Store,
        repo: &mut Repository,
        writing: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        match writing {
            true => store.settle().and_then(|()| Ok(repo.refresh()?)),
            false => store.follow().and_then(|()| Ok(repo.follow()?)),
        }
    }

    /// The command of a request as it is to run, or what the request is
    /// answered with instead. A command that writes is refused once a
    /// sync failed: it would append behind what that sync left in doubt.
    fn prepared(payload: &[u8], group: &GroupCommit) -> Res<Result<Execution, daemon::Response>> {
        let req = Request::decode(payload)?;
        let args = std::iter::once("alt".into()).chain(req.args.iter().map(Into::into));
        let parsed = match machine::parse(args.collect()) {
            Ok(parsed) => parsed,
            Err(response) => return Ok(Err(response)),
        };
        alt_cli::begin_command();
        let id = Identity::from_map(&req.env);
        let execution =
            match Execution::prepare(parsed, req.cwd.clone(), id, req.id, req.drawn, None) {
                Ok(execution) => execution,
                Err(response) => return Ok(Err(response)),
            };
        match group.failed().filter(|_| execution.writing) {
            Some(error) => {
                let stopped = format!(
                    "writes are stopped until the daemon is started again: a sync failed: {error}"
                );
                let id = execution.id.as_ref().map(|id| machine::hex(id));
                let refusal = Failure::refusal("precondition_failed", stopped);
                Ok(Err(refusal.response(execution.parsed.json, id.as_deref())))
            }
            None => Ok(Ok(execution)),
        }
    }

    /// Reads one request, runs it against the held store/repo, writes back.
    /// Framing I/O happens outside the lock; only `handle` (refresh + dispatch)
    /// holds it, so the serialized section is the store work, not the wire I/O.
    fn serve(
        shared: &Shared,
        group: &GroupCommit,
        sink: &StoreSink,
        mut stream: UnixStream,
    ) -> Res<()> {
        let payload = alt_cli::daemon_meta::asked(&mut stream)?;
        let execution = match prepared(&payload, group)? {
            Ok(execution) => execution,
            Err(response) => {
                daemon::write_frame(&mut stream, &response.encode())?;
                return Ok(());
            }
        };
        let (response, operations, ticket, barrier_ok) = {
            let mut guard = shared.take();
            let (store, repo) = &mut *guard;
            let refreshed = bring_up(store, repo, execution.writing);
            // operations that were never synced and name objects which are
            // not stored are left out by a process that opens the store
            // for this one command: the client, when it gets no answer
            if !execution.writing && refreshed.is_ok() && store.holds_unconfirmed()? {
                return Ok(());
            }
            let (mut response, operations) = match refreshed {
                Ok(()) => execution.on_store(store, repo),
                Err(error) => (execution.failure(error.as_ref()), Vec::new()),
            };
            let mut barrier_ok = true;
            if let Err(error) = store.odb_mut().flush_pending() {
                response = not_durable(&execution, machine::causes(&error));
                barrier_ok = false;
            }
            // a command that leaves what it wrote unsynced waits for no fsync
            let synced = execution.writing && !alt_os::durability::unsynced();
            let ticket = synced.then(|| group.assign());
            (response, operations, ticket, barrier_ok)
        };
        let response = if barrier_ok {
            match ticket
                .map(|ticket| group.await_durable(sink, ticket))
                .transpose()
            {
                Ok(_) => execution.publish(response, operations),
                Err(error) => not_durable(&execution, error),
            }
        } else {
            response
        };
        daemon::write_frame(&mut stream, &response.encode())?;
        Ok(())
    }
}
