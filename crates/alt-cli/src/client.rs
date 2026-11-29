//! The `alt` client routing hot commands through the per-repo `altd` daemon, so
//! each invocation skips the store open (mmap packs, read `map.alt`, replay the
//! op log). The daemon is a transparent performance cache; local-first means it
//! is never a dependency.
//!
//! Routed commands: the reads (`status`/`branch`/`diff` against the held
//! `Store`, `log` against the held `Repository`) and the native
//! writes (`add`/`commit`/`switch`/`merge`/`flow`/`undo`).
//!
//! Fallback for a read is **at-most-once**: a read is idempotent, so any failure
//! falls through to running it directly.
//!
//! A write is **exactly-once**. It carries a client-chosen idempotency id;
//! the daemon stamps it on the ref transaction and, on a same-id retry, detects
//! the write as already applied and acks instead of re-running it (the index is
//! durable, so this holds even across a daemon restart). So [`serve_write`]:
//! generates one id, sends it, and — if the response is lost after the request
//! went out ([`Outcome::LostAfterSend`]) — retries with the *same* id until it
//! gets a response or a deadline elapses. The only path that falls back to a
//! keyless direct run is a first-attempt [`Outcome::NotSent`] (the request never
//! reached any daemon, so nothing was applied and a direct run cannot double
//! it). Once a request has gone out, the client never falls back to a direct run
//! (a keyless run cannot be deduplicated); it either gets an ack or, after the
//! deadline, surfaces the at-most-once error.

#[cfg(unix)]
pub use imp::{
    Outcome, disabled, is_idempotent, routes_through_daemon, serve_write, stay_direct, try_serve,
};

/// Whether this process runs `command` itself and asks no daemon to.
pub fn runs_here(command: &crate::cli::Command) -> bool {
    #[cfg(unix)]
    return disabled() || !routes_through_daemon(command);
    #[cfg(not(unix))]
    true
}

#[cfg(unix)]
mod imp {
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use crate::cli::Command as Cmd;
    use crate::daemon::{self, Request, Response};
    use crate::daemon_meta::{self, Daemon};

    /// What came of trying to serve a request through the daemon. The three-way
    /// split exists for the at-most-once write contract: `NotSent` is always
    /// safe to fall back from, `LostAfterSend` is not (for a write).
    pub enum Outcome {
        /// A complete response came back; use it.
        Served(Response),
        /// The request never reached the daemon (couldn't connect, spawn, or
        /// finish sending). The daemon did nothing — safe to run directly.
        NotSent,
        /// The request was sent but the response was lost (the daemon died
        /// mid-flight). The command may have taken effect.
        LostAfterSend,
    }

    /// Whether the daemon serves this command at all: the reads it amortizes via
    /// the held `Store`/`Repository`, plus the native writes. cat-file and
    /// rev-parse are pure reads that an agent often runs hundreds of times per
    /// session — routing them through the daemon trades ~140 ms cold open per
    /// invocation for a ~2 ms warm hit.
    pub fn routes_through_daemon(cmd: &Cmd) -> bool {
        matches!(
            cmd,
            Cmd::Status { .. }
                | Cmd::Branch { .. }
                | Cmd::Diff { .. }
                | Cmd::Log(_)
                | Cmd::OpLog { .. }
                | Cmd::Add { .. }
                | Cmd::Commit(_)
                | Cmd::Switch { .. }
                | Cmd::Restore(_)
                | Cmd::Checkout(_)
                | Cmd::Reset(_)
                | Cmd::Rm(_)
                | Cmd::Mv(_)
                | Cmd::Stash(_)
                | Cmd::Merge { .. }
                | Cmd::Flow { .. }
                | Cmd::Undo { .. }
                | Cmd::CatFile(_)
                | Cmd::RevParse { .. }
                | Cmd::Reflog(_)
                | Cmd::Complete(_)
                | Cmd::Prompt(_)
        )
    }

    /// Whether re-running the command is harmless — the reads. A bare `branch`
    /// (no name, no `-d`) lists branches and so is a read; `branch <name>` and
    /// `branch -d` mutate refs and are writes. Writes route through
    /// [`serve_write`] (exactly-once via an idempotency id), reads through
    /// [`try_serve`] (at-most-once direct fallback).
    pub fn is_idempotent(cmd: &Cmd) -> bool {
        matches!(
            cmd,
            Cmd::Status { .. }
                | Cmd::Diff { .. }
                | Cmd::Log(_)
                | Cmd::OpLog { .. }
                | Cmd::CatFile(_)
                | Cmd::RevParse { .. }
                | Cmd::Reflog(_)
                | Cmd::Complete(_)
                | Cmd::Prompt(_)
                | Cmd::Branch(crate::branch_args::Branch {
                    name: None,
                    delete: None,
                    ..
                })
        )
    }

    /// `ALT_NO_DAEMON` (any value) forces the direct path — the escape hatch the
    /// local-first contract promises.
    pub fn disabled() -> bool {
        DIRECT.load(Ordering::Relaxed) || std::env::var_os("ALT_NO_DAEMON").is_some()
    }

    static DIRECT: AtomicBool = AtomicBool::new(false);

    /// Makes the rest of this process run its commands itself.
    pub fn stay_direct() {
        DIRECT.store(true, Ordering::Relaxed);
    }

    /// How long [`serve_write`] keeps retrying a same-id write whose response
    /// was lost before it gives up and surfaces the at-most-once error.
    const WRITE_RETRY_BUDGET: Duration = Duration::from_secs(10);

    /// Serves a read through the daemon for the repo at `alt_dir`, spawning one
    /// if none is listening. Reads are idempotent, so this is a single attempt
    /// with no id: the caller falls back to a direct run on `NotSent` *or*
    /// `LostAfterSend`.
    pub fn try_serve(alt_dir: &Path, request: &Request) -> Outcome {
        send_once(alt_dir, request)
    }

    /// Serves a non-idempotent write through the daemon with exactly-once
    /// semantics. Generates one idempotency id and sends it; if the request went
    /// out but the response was lost, retries with the *same* id until a response
    /// arrives or [`WRITE_RETRY_BUDGET`] elapses — the daemon dedups a completed
    /// write (durably, so even across a respawn). Returns:
    /// - `Served` once any attempt gets a response (the daemon ran it, or acked a
    ///   prior application);
    /// - `NotSent` only if the *first* attempt never reached a daemon (nothing was
    ///   applied, so the caller may safely run it directly);
    /// - `LostAfterSend` if the budget runs out after the request had gone out —
    ///   the caller surfaces the at-most-once error rather than risk a double run
    ///   (a direct run carries no id and could not be deduplicated).
    pub fn serve_write(alt_dir: &Path, request: &Request) -> Outcome {
        let mut sent = false;
        let deadline = Instant::now() + WRITE_RETRY_BUDGET;
        loop {
            match send_once(alt_dir, request) {
                Outcome::Served(resp) => return Outcome::Served(resp),
                // first attempt never reached a daemon → nothing ran, fall back
                Outcome::NotSent if !sent => return Outcome::NotSent,
                // either the request went out and the response was lost, or a
                // later attempt couldn't reconnect. The write may have applied,
                // so we must not fall back to a keyless direct run — keep
                // retrying the same id (a respawned daemon rebuilds the durable
                // dedup index and will ack a completed write) until the deadline.
                Outcome::LostAfterSend | Outcome::NotSent => {
                    sent = true;
                    if Instant::now() >= deadline {
                        return Outcome::LostAfterSend;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }

    /// One attempt to serve `request` through the daemon, spawning a daemon if
    /// none is listening. The boundary between `NotSent` and `LostAfterSend` is whether
    /// the request frame was fully written: a partial/failed write leaves no
    /// decodable frame, so the daemon never executes; once the frame is out, it
    /// may.
    fn send_once(alt_dir: &Path, request: &Request) -> Outcome {
        let sock = alt_dir.join("daemon.sock");
        let Some(mut stream) = connect_or_spawn(alt_dir, &sock) else {
            return Outcome::NotSent;
        };
        if daemon::write_frame(&mut stream, &request.encode()).is_err() {
            return Outcome::NotSent;
        }
        // the request is out — from here a failure may have left the command
        // executed, so it is no longer safe to fall back for a write
        match daemon::read_frame(&mut stream) {
            Ok(payload) => match Response::decode(&payload) {
                Ok(resp) => Outcome::Served(resp),
                Err(_) => Outcome::LostAfterSend,
            },
            Err(_) => Outcome::LostAfterSend,
        }
    }

    /// Connects to this program's own daemon on `sock`, starting it when
    /// it does not run. `None` when it cannot be reached, and when another
    /// daemon keeps answering there: the caller then runs the command
    /// itself.
    ///
    /// Which daemon answers is told by `daemon.meta` ([`daemon_meta`]). A
    /// daemon of another build, or one that does not declare what this
    /// program needs of it, is sent SIGTERM and given two seconds to stop
    /// answering. One that left no meta is not known and is left alone, as
    /// is this program's own daemon when it looks for locales elsewhere.
    fn connect_or_spawn(alt_dir: &Path, sock: &Path) -> Option<UnixStream> {
        let running = daemon_meta::read(alt_dir);
        if running == Daemon::Ours
            && let Ok(stream) = UnixStream::connect(sock)
        {
            return Some(stream);
        }
        if UnixStream::connect(sock).is_ok() {
            let Daemon::Other(pid) = running else {
                return None;
            };
            let _ = alt_os::sys::kill(pid as i32, alt_os::sys::SIGTERM);
            let deadline = Instant::now() + Duration::from_secs(2);
            while UnixStream::connect(sock).is_ok() {
                if Instant::now() >= deadline {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // a daemon cannot listen at a path longer than a socket address
        // holds, and one that could not start is not started over and over
        if sock.as_os_str().len() >= SOCKET_PATH_MAX || CANNOT_START.load(Ordering::Relaxed) {
            return None;
        }
        started(spawn_daemon(alt_dir)?, alt_dir, sock)
    }

    /// Waits for the daemon `child` to answer on `sock` as this
    /// program's own: it listens before it writes its meta, and the
    /// request waits for both, five seconds at most. A daemon that
    /// answers in the place of `child` and is another's is not waited for.
    fn started(mut child: std::process::Child, alt_dir: &Path, sock: &Path) -> Option<UnixStream> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let (mut stream, mut gone) = (None, false);
        loop {
            // looked at first: a daemon that is gone answers no more, and
            // what answers from then on is one another client started
            if !gone && !matches!(child.try_wait(), Ok(None)) {
                (stream, gone) = (None, true);
            }
            stream = stream.or_else(|| UnixStream::connect(sock).ok());
            match stream.as_ref().map(|_| daemon_meta::read(alt_dir)) {
                Some(Daemon::Ours) => return stream,
                // the daemon that listens in the place of the one that is
                // gone says it is not this program's: it never will be
                Some(Daemon::Other(_) | Daemon::Elsewhere) if gone => return None,
                _ => {}
            }
            // one that could not start, with none in its place, is not
            // waited for
            if gone && stream.is_none() {
                CANNOT_START.store(true, Ordering::Relaxed);
                return None;
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A daemon this process started was gone at once and none answered
    /// in its place: this process starts no other.
    static CANNOT_START: AtomicBool = AtomicBool::new(false);

    /// The bytes the path of a socket has room for in its address, the
    /// byte that ends it among them.
    const SOCKET_PATH_MAX: usize = if cfg!(target_os = "linux") { 108 } else { 104 };

    /// Spawns `altd <alt-dir>` detached as a background daemon. `altd` sits next
    /// to the running `alt` binary. `None` if it can't be located or spawned.
    /// The child is kept to tell whether it still runs.
    fn spawn_daemon(alt_dir: &Path) -> Option<std::process::Child> {
        let altd = std::env::current_exe().ok()?.with_file_name("altd");
        Command::new(altd)
            .arg(alt_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    }
}
