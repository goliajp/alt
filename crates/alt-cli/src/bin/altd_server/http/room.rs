//! The connections the process has files for, and the line of those that
//! wait for one.
//!
//! A server that took connections until it could open nothing would have
//! no file left to answer them with. So it counts: the files it may have
//! open, less those that are open now and are no connection's (what it
//! was started with, the repositories it keeps open, what the requests
//! under way have made), less what its workers may yet open for a request
//! each. What is left is for connections, three files each (the socket,
//! the handle it is watched through and the file a body is received into)
//! and one more for a connection that waits in line behind it.
//!
//! A connection beyond that is taken all the same, so that it is not left
//! to wait unanswered: it stands in the line, oldest first, for as long as
//! the head of a request may take to come, and is then told with a 503
//! that the server has no room. One that finds the line full, or its
//! address at the part an address may have, is told so at once.

use std::collections::VecDeque;
use std::net::{IpAddr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::counted::{Held, Taken};
use super::{Open, Response, Shared, connection, paced, peers};

/// The files of a connection that is served.
const SERVED: usize = 3;
/// The files of one that waits in line.
const WAITING: usize = 1;
/// The files a request under way has open at the most beside those of its
/// connection and of its repository: a fetch writes its response and the
/// pack in it, and has both open again to send them.
const A_REQUEST: usize = 4;
/// How long what was counted of the open files holds.
const COUNTED_FOR: Duration = Duration::from_millis(50);

/// What decides how many connections are served at once.
pub(super) struct Room {
    /// the files the process may have open
    files: usize,
    /// those kept free for the requests of the workers
    kept: usize,
    /// the connections it is told to serve at the most
    most: usize,
    /// the files open that are no connection's, and when they were counted
    others: Option<(usize, Instant)>,
}

/// A connection that waits for room, and until when.
struct Waits {
    taken: Taken,
    peer: IpAddr,
    until: Instant,
}

/// Those that wait, oldest first, and how many are being told there is
/// no room: each of them is a file as well.
#[derive(Default)]
pub(super) struct Line {
    waiting: VecDeque<Waits>,
    refused: usize,
}

/// The files the process has open.
fn open_files() -> usize {
    let listed = std::fs::read_dir("/proc/self/fd").or_else(|_| std::fs::read_dir("/dev/fd"));
    // the listing is a file of its own while it is read
    listed.map_or(0, |listed| listed.count().saturating_sub(1))
}

impl Room {
    /// For a server of `workers` told to serve `most` connections.
    pub(super) fn of(most: usize, workers: usize) -> Room {
        let mut limit = alt_os::sys::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: `limit` is a valid rlimit for the call to fill in
        let read = unsafe { alt_os::sys::getrlimit(alt_os::sys::RLIMIT_NOFILE, &mut limit) };
        let files = match read {
            0 => usize::try_from(limit.rlim_cur).unwrap_or(usize::MAX),
            _ => usize::MAX,
        };
        Room {
            files,
            kept: workers.saturating_mul(A_REQUEST),
            most,
            others: None,
        }
    }

    /// How many connections may be served at once now, where `own` tells
    /// how many files the connections have open; the files of the process
    /// are counted again once the last count is old. A file is counted
    /// as a connection's from after it is opened until before it is
    /// closed, and `own` is asked before and after the files are listed:
    /// what is taken for a file of no connection is never too little
    /// but where connections came and went both while they were listed.
    pub(super) fn now(&mut self, own: &dyn Fn() -> usize) -> usize {
        let counted = Instant::now();
        let fresh = |(_, at): &(usize, Instant)| counted.duration_since(*at) < COUNTED_FOR;
        let others = match self.others.filter(fresh) {
            Some((others, _)) => others,
            None => {
                let before = own();
                let open = open_files();
                let others = open.saturating_sub(before.min(own()));
                self.others = Some((others, counted));
                others
            }
        };
        served_of(self.files, others, self.kept, self.most)
    }
}

/// How many connections are served at once where the process may have
/// `files` open, `others` are open that are no connection's and `kept`
/// are left to the requests: no more than `most`, and one at the least.
fn served_of(files: usize, others: usize, kept: usize, most: usize) -> usize {
    let free = files.saturating_sub(others).saturating_sub(kept);
    (free / (SERVED + WAITING)).clamp(1, most.max(1))
}

/// What a connection from an address is told once the server has no room.
fn refuse(shared: Arc<Shared>, taken: Taken) {
    let told = move || {
        let refusal = Response::from_string("the server has no room for another connection\n");
        let (stream, counted) = taken.apart();
        let mut source = paced::Source::new(stream, shared.limits, None);
        source.counted = Some(Box::new(counted));
        let sent = refusal.with_status_code(503).outgoing(true, false);
        let _ = sent.send(&mut source);
        source.close();
        shared.line.0.lock().expect("line").refused -= 1;
        shared.line.1.notify_all();
    };
    let thread = std::thread::Builder::new().stack_size(64 * 1024);
    // one that cannot be started lets go of the connection
    let _ = thread.name("refused".into()).spawn(told);
}

impl Shared {
    /// Serves the connection `stream` from `peer` where there is room for
    /// it, has it wait where the line has, and refuses it otherwise.
    fn take(self: &Arc<Self>, taken: Taken, peer: IpAddr) {
        let mut line = self.line.0.lock().expect("line");
        let lined = line.waiting.len() + line.refused;
        let room = self.room_now();
        // none passes those that wait
        if line.waiting.is_empty() {
            match self.open(peer, room) {
                Ok(open) => return serve(open, taken),
                Err(true) => {}
                Err(false) => return self.refused(line, taken, room),
            }
        }
        // nor does one address take the line
        let counted = peers::counted(peer, self.here).is_some();
        let its = line.waiting.iter().filter(|waits| waits.peer == peer);
        if lined >= room || (counted && its.count() >= self.part(room)) {
            return self.refused(line, taken, room);
        }
        let until = Instant::now() + self.limits.grace;
        line.waiting.push_back(Waits { taken, peer, until });
        self.line.1.notify_all();
    }

    /// Tells `stream` there is no room, unless as many are being told so
    /// as there is room for: then it is closed without a word.
    fn refused(
        self: &Arc<Self>,
        mut line: std::sync::MutexGuard<'_, Line>,
        taken: Taken,
        room: usize,
    ) {
        if line.waiting.len() + line.refused < room.saturating_mul(2) {
            line.refused += 1;
            drop(line);
            refuse(Arc::clone(self), taken);
        }
    }

    /// How many connections may be served at once as the files stand.
    fn room_now(&self) -> usize {
        let own = || self.files.load(Ordering::Acquire);
        self.room.lock().expect("room").now(&own)
    }

    /// The connections an address that is not of this host may have of
    /// `room`: a quarter, and no more than it is told.
    pub(super) fn part(&self, room: usize) -> usize {
        self.limits.each.min((room / 4).max(1))
    }

    /// Serves those of the `line` there is room for, oldest first, and
    /// refuses those that have waited their time. How long until the
    /// next has.
    fn advance(self: &Arc<Self>, line: &mut Line) -> Option<Duration> {
        loop {
            let room = self.room_now();
            let first = line.waiting.front()?;
            let left = first.until.checked_duration_since(Instant::now());
            let Some(left) = left.filter(|left| !left.is_zero()) else {
                let late = line.waiting.pop_front().expect("the first");
                line.refused += 1;
                refuse(Arc::clone(self), late.taken);
                continue;
            };
            match self.open(first.peer, room) {
                Ok(open) => {
                    let next = line.waiting.pop_front().expect("the first");
                    serve(open, next.taken);
                }
                Err(true) => return Some(left),
                Err(false) => {
                    let over = line.waiting.pop_front().expect("the first");
                    line.refused += 1;
                    refuse(Arc::clone(self), over.taken);
                }
            }
        }
    }

    /// Tells the line that a connection has ended.
    pub(super) fn ended(&self) {
        let _line = self.line.0.lock().expect("line");
        self.line.1.notify_all();
    }
}

fn serve(open: Open, taken: Taken) {
    let serve = move || connection(open, taken);
    let thread = std::thread::Builder::new().stack_size(256 * 1024);
    // one that cannot be started lets go of the connection
    let _ = thread.name("connection".into()).spawn(serve);
}

/// Takes the connections that come to `listener`, and has the line move
/// as connections end and as those in it have waited their time.
pub(super) fn listen(listener: TcpListener, shared: Arc<Shared>) -> std::io::Result<()> {
    let moved = Arc::clone(&shared);
    std::thread::Builder::new()
        .name("line".into())
        .spawn(move || {
            let mut line = moved.line.0.lock().expect("line");
            loop {
                // the files are counted again before long, whatever ends
                let wait = moved.advance(&mut line).unwrap_or(Duration::from_secs(1));
                let wait = wait.min(Duration::from_secs(1));
                line = moved.line.1.wait_timeout(line, wait).expect("line").0;
            }
        })?;
    std::thread::Builder::new()
        .name("accept".into())
        .spawn(move || {
            // a connection that cannot be taken is most often one too
            // many files open, and stays in the queue: the next try
            // waits, longer each time, for one to be closed
            let mut pause = Duration::ZERO;
            loop {
                let Ok((stream, _)) = listener.accept() else {
                    pause = (pause * 2).clamp(Duration::from_millis(5), Duration::from_secs(1));
                    std::thread::sleep(pause);
                    continue;
                };
                pause = Duration::ZERO;
                let peer = stream.peer_addr();
                let counted = Held::of(&shared, 1);
                if let Ok(peer) = peer {
                    shared.take(Taken::of(counted, stream), peer.ip());
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::served_of;

    /// With the files a shell gives by default on macOS and on Linux, and
    /// with as many as a service is given: twenty-three open at rest, the
    /// server's own and one repository, and four workers.
    #[test]
    fn the_connections_served_are_what_the_files_leave_room_for() {
        let (others, kept) = (23, 4 * super::A_REQUEST);
        assert_eq!(served_of(256, others, kept, 256), 54);
        assert_eq!(served_of(1024, others, kept, 256), 246);
        assert_eq!(served_of(65536, others, kept, 256), 256);
        assert_eq!(served_of(65536, others, kept, 100_000), 16374);
        // sixteen repositories kept open leave less
        assert_eq!(served_of(1024, 5 + 16 * 18, kept, 256), 178);
        // and where they leave nothing, one connection is served all the same
        assert_eq!(served_of(256, 5 + 16 * 18, kept, 256), 1);
        assert_eq!(served_of(48, others, kept, 256), 2);
    }
}
