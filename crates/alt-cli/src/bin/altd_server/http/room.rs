//! The connections the process has files for.
//!
//! A connection is two files, its socket and the handle it is watched
//! through, and what its requests ask for opens more: repositories, packs,
//! the files bodies are received into. A server that took connections
//! until it could open nothing would have none left to answer them with,
//! so it takes them for a part of the files it may have open, and leaves
//! the rest in the queue of the listener until one ends.

use std::sync::atomic::Ordering;

use super::Shared;

/// How many connections may be open at once for the files the process
/// may have open: half of those are theirs.
pub(super) fn of_files() -> usize {
    let mut limit = alt_os::sys::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid rlimit for the call to fill in
    let read = unsafe { alt_os::sys::getrlimit(alt_os::sys::RLIMIT_NOFILE, &mut limit) };
    match read {
        0 => usize::try_from(limit.rlim_cur / 4).map_or(usize::MAX, |room| room.max(1)),
        _ => usize::MAX,
    }
}

impl Shared {
    /// Waits until fewer than `room` connections are open.
    pub(super) fn wait_for_room(&self, room: usize) {
        let mut ended = self.ended.0.lock().expect("connections");
        while self.open.load(Ordering::Acquire) >= room {
            ended = self.ended.1.wait(ended).expect("connections");
        }
    }

    /// Tells the listener that a connection has ended.
    pub(super) fn ended(&self) {
        let _ended = self.ended.0.lock().expect("connections");
        self.ended.1.notify_all();
    }
}
