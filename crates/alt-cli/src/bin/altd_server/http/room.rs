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
//! and two more: as many connections as are served may wait in line, and
//! as many again may be being told that there is no room, a socket each.
//!
//! A connection beyond that is taken all the same, so that it is not left
//! to wait unanswered: it stands in the line, oldest first, for as long as
//! the head of a request may take to come, and is then told with a 503
//! that the server has no room. One that finds the line full, or its
//! address at the part an address may have, is told so at once.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::counted::Taken;
use super::{Open, Shared, peers};

mod threads;

pub(super) use threads::listen;

/// The files of a connection that is served.
const SERVED: usize = 3;
/// Those of one that waits in line and of one that is being told there
/// is no room: there may be one of each for each that is served.
const WAITING: usize = 2;
/// The files a request under way has open at the most beside those of its
/// connection and of its repository: a fetch writes its response and the
/// pack in it, and has both open again to send them.
const A_REQUEST: usize = 4;
/// The files taken to be open and no connection's where they cannot be
/// listed at all: the five a server has at rest and six repositories
/// kept open, some nineteen each.
const UNLISTED: usize = 128;
/// How long the count of the open files holds.
const COUNTED_FOR: Duration = Duration::from_millis(50);
/// How long the line waits at the most before it looks again.
const AGAIN: Duration = Duration::from_secs(1);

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
    /// the open files could be listed when the server began
    listed: bool,
}

/// A connection that waits for room, and until when.
pub(super) struct Waits {
    taken: Taken,
    peer: IpAddr,
    until: Instant,
}

/// Those that wait, oldest first, and how many are being told there is
/// no room: each of them is a file as well.
#[derive(Default)]
pub(super) struct Line {
    pub(super) waiting: VecDeque<Waits>,
    pub(super) refused: usize,
}

/// The files the process has open; with none left to open, they cannot
/// be listed.
fn open_files() -> Option<usize> {
    let listed = std::fs::read_dir("/proc/self/fd").or_else(|_| std::fs::read_dir("/dev/fd"));
    // the listing is a file of its own while it is read
    Some(listed.ok()?.count().saturating_sub(1))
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
            // then there are files left to list them with
            listed: open_files().is_some(),
        }
    }

    /// How many connections may be served at once now, where `own` tells
    /// how many files the connections have open; the files of the process
    /// are counted again once the last count is old.
    pub(super) fn now(&mut self, own: &dyn Fn() -> usize) -> usize {
        self.with(own, &open_files)
    }

    /// As [`Room::now`], where `open` tells the files the process has
    /// open. Where it cannot, none is taken to be free: there is none
    /// left to list them with. Where it never could, as with no `/proc`,
    /// so many are taken to be open as a server has. A file is counted
    /// as a connection's from after it is opened until before it is
    /// closed, and `own` is asked before and after the files are listed:
    /// what is taken for a file of no connection is never too little
    /// but where connections came and went both while they were listed.
    fn with(&mut self, own: &dyn Fn() -> usize, open: &dyn Fn() -> Option<usize>) -> usize {
        let counted = Instant::now();
        let fresh = |(_, at): &(usize, Instant)| counted.duration_since(*at) < COUNTED_FOR;
        let others = match self.others.filter(fresh) {
            Some((others, _)) => others,
            None => {
                let before = own();
                let ours = |open: usize| open.saturating_sub(before.min(own()));
                let unlisted = if self.listed { self.files } else { UNLISTED };
                let others = open().map_or(unlisted, ours);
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

/// What becomes of a connection, done once the line is let go of.
enum Due {
    Serve(Open, Taken),
    Refuse(Taken),
}

impl Due {
    fn done(self, shared: &Arc<Shared>) {
        match self {
            Due::Serve(open, taken) => threads::serve(open, taken),
            Due::Refuse(taken) => threads::refuse(shared, taken),
        }
    }
}

/// What the room is counted from where the open files cannot be listed
/// and `files` may be open.
fn counted_from(files: usize) -> String {
    let leave = match files {
        usize::MAX => "files without a limit leave".to_owned(),
        files => format!("{files} files leave"),
    };
    format!("the room is what {leave} with {UNLISTED} taken to be open")
}

impl super::Server {
    /// How many connections are served at once, as the files stand now.
    pub(crate) fn room(&self) -> usize {
        let own = self.shared.files.load(Ordering::Acquire);
        self.shared.room.lock().expect("room").now(&|| own)
    }

    /// What the room is counted from where the server cannot list the
    /// files it has open.
    pub(crate) fn unlisted(&self) -> Option<String> {
        let room = self.shared.room.lock().expect("room");
        (!room.listed).then(|| counted_from(room.files))
    }
}

impl Shared {
    /// Serves the connection from `peer` where there is room for it, has
    /// it wait where the line has, and refuses it otherwise.
    fn take(self: &Arc<Self>, taken: Taken, peer: IpAddr) {
        // the line is let go of before a thread is started
        let due = self.placed(taken, peer);
        if let Some(due) = due {
            due.done(self);
        }
    }

    /// What is to be done with a connection that came, unless it stands
    /// in the line now or is closed without a word.
    fn placed(self: &Arc<Self>, taken: Taken, peer: IpAddr) -> Option<Due> {
        let mut line = self.line.0.lock().expect("line");
        let lined = line.waiting.len() + line.refused;
        let room = self.room_now();
        // none passes those that wait
        if line.waiting.is_empty() {
            match self.open(peer, room) {
                Ok(open) => return Some(Due::Serve(open, taken)),
                Err(true) => {}
                Err(false) => return line.turned_away(taken, room),
            }
        }
        // nor does one address take the line
        let counted = peers::counted(peer, self.here).is_some();
        let its = line.waiting.iter().filter(|waits| waits.peer == peer);
        if lined >= room || (counted && its.count() >= self.part(room)) {
            return line.turned_away(taken, room);
        }
        let until = Instant::now() + self.limits.grace;
        line.waiting.push_back(Waits { taken, peer, until });
        self.line.1.notify_all();
        None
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

    /// The next of the `line` to be served, as there is room for it, or
    /// to be refused, as it has waited its time; with none, how long
    /// until the first has.
    fn next(self: &Arc<Self>, line: &mut Line) -> Result<Due, Option<Duration>> {
        let room = self.room_now();
        let first = line.waiting.front().ok_or(None)?;
        let left = first.until.checked_duration_since(Instant::now());
        let left = left.filter(|left| !left.is_zero());
        let open = match left {
            Some(left) => match self.open(first.peer, room) {
                Ok(open) => Some(open),
                Err(true) => return Err(Some(left)),
                Err(false) => None,
            },
            None => None,
        };
        let first = line.waiting.pop_front().expect("the first");
        Ok(match open {
            Some(open) => Due::Serve(open, first.taken),
            None => {
                line.refused += 1;
                Due::Refuse(first.taken)
            }
        })
    }

    /// Tells the line that a connection has ended.
    pub(super) fn ended(&self) {
        let _line = self.line.0.lock().expect("line");
        self.line.1.notify_all();
    }

    /// One of the refused has been told.
    fn told(&self) {
        self.line.0.lock().expect("line").refused -= 1;
        self.line.1.notify_all();
    }
}

impl Line {
    /// Counts a connection among those told there is no room, unless as
    /// many are being told so as there is `room` for: then it is closed
    /// without a word.
    fn turned_away(&mut self, taken: Taken, room: usize) -> Option<Due> {
        if self.waiting.len() + self.refused >= room.saturating_mul(2) {
            return None;
        }
        self.refused += 1;
        Some(Due::Refuse(taken))
    }
}

#[cfg(test)]
mod tests;
