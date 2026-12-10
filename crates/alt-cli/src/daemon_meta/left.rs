//! What a daemon that was stopped left listening. Once its process has
//! ended, what it listened with may still take a connection for a while,
//! and hang up on it, where another process holds it too; a daemon
//! started then would take that for one that runs, and a command for one
//! that answers in its place. It is told apart from what listens at the
//! same place later by the sockets the process held while it ran.

use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use super::{Halted, Reached, reach};

/// What the process `named` listened with at `sock`.
pub(super) struct Left<'a> {
    sock: &'a Path,
    named: u32,
    /// the sockets that listen that it held, as the system tells them
    ours: Vec<u64>,
}

impl<'a> Left<'a> {
    /// What the process `named`, which listens at `sock`, listens with:
    /// asked for while it runs.
    pub(super) fn of(sock: &'a Path, named: u32) -> Self {
        let ours = alt_os::socket::listening_of(named);
        Left { sock, named, ours }
    }

    /// Waits, once the process has ended, for what it listened with to
    /// take no connection, no longer than `until`. Each wait is for what
    /// the system tells of: the end of a connection taken into the queue,
    /// and the lock beside the socket let go of.
    /// What it left at the socket is taken away once it is gone.
    pub(super) fn gone(&self, until: Instant) -> Halted {
        let halted = self.gone_by(until, reach);
        if halted == Halted::Stopped {
            super::owned::clear_left(self.sock, self.named);
        }
        halted
    }

    /// [`gone`](Self::gone), with each connection made by `reach`.
    fn gone_by(&self, until: Instant, reach: impl Fn(&Path) -> Reached) -> Halted {
        let left = || until.saturating_duration_since(Instant::now());
        loop {
            // a queue that takes connections and hangs up on each at once
            // is asked of no longer than the rest
            if left().is_zero() {
                return Halted::Lingers(self.holders());
            }
            match reach(self.sock) {
                Reached::Nobody => return Halted::Stopped,
                Reached::Taken(taken) if !self.queued(&taken) => return Halted::Stopped,
                // woken when the queue is gone, or the connection was taken
                // from it and hung up on: it is asked again then
                Reached::Taken(taken) => {
                    if !hung_up(&taken, left()) {
                        return Halted::Lingers(self.holders());
                    }
                }
                // what takes no connection there is another's that listens
                // in its place, which the caller asks of as it would of any
                Reached::Full if self.taken_over() => return Halted::Stopped,
                // a process that holds the queue and the lock too lets go of
                // both as it ends; with none to wait for, it is not known
                // when the queue goes
                Reached::Full => {
                    if !super::owned::let_go(self.sock, left()) {
                        return Halted::Lingers(self.holders());
                    }
                }
            }
        }
    }

    /// Whether the connection `taken` was taken into a queue the process
    /// held. Linux tells the process that listened with it, macOS the one
    /// that last took a connection from it: there it is one that holds
    /// what the process held. macOS tells none once the connection was
    /// taken and hung up on, which is what a daemon started in the place
    /// does not do: it waits for a request.
    fn queued(&self, taken: &UnixStream) -> bool {
        let Ok(told) = alt_os::socket::peer_process(taken) else {
            return true;
        };
        told == self.named || (cfg!(target_os = "macos") && self.holders().contains(&told))
    }

    /// Whether a socket other than those the process held listens at the
    /// socket, or beside it by the name [`listen`](super::listen) gives a
    /// daemon's before it is renamed into place: another daemon's, which
    /// was started in its place.
    fn taken_over(&self) -> bool {
        let Ok(bound) = super::address(self.sock) else {
            return false;
        };
        let Some(dir) = bound.parent() else {
            return false;
        };
        alt_os::socket::listeners(dir).iter().any(|other| {
            let made = super::address(&super::owned::made_at(self.sock, other.process));
            let there = other.path == bound || made.is_ok_and(|made| other.path == made);
            there && !self.ours.contains(&other.socket)
        })
    }

    /// The processes other than the one stopped that hold what it
    /// listened with.
    fn holders(&self) -> Vec<u32> {
        let mut found = alt_os::socket::holding(&self.ours);
        found.retain(|holder| *holder != self.named);
        found
    }
}

/// Waits for `taken` to be hung up on, no longer than `within`: whether
/// it was, or the queue it waited in is gone.
fn hung_up(taken: &UnixStream, within: Duration) -> bool {
    let until = Instant::now() + within;
    loop {
        let mut fds = [alt_os::sys::pollfd {
            fd: taken.as_raw_fd(),
            events: alt_os::sys::POLLIN,
            revents: 0,
        }];
        let left = until.saturating_duration_since(Instant::now());
        // a part of a millisecond left is waited for whole, not as none
        let ms = i32::try_from(left.as_nanos().div_ceil(1_000_000)).unwrap_or(i32::MAX);
        // SAFETY: the array is as long as it is said to be
        match unsafe { alt_os::sys::poll(fds.as_mut_ptr(), 1, ms) } {
            0 => return false,
            -1 if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => {}
            _ => return true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A queue that hangs up on each connection before it is asked of is
    /// waited for no longer than there is time: the wait never blocks
    /// then, and only the time it has ends it.
    #[test]
    fn a_queue_that_hangs_up_before_it_is_asked_of_is_waited_for_no_longer_than_there_is_time() {
        let (said, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // its own process told as the one that listened, where it can be
            let left = Left {
                sock: Path::new("/nowhere/daemon.sock"),
                named: std::process::id(),
                ours: Vec::new(),
            };
            let hung_up = |_: &Path| {
                let (taken, other) = UnixStream::pair().unwrap();
                drop(other);
                Reached::Taken(taken)
            };
            let until = Instant::now() + Duration::from_millis(200);
            said.send(left.gone_by(until, hung_up))
        });
        let halted = heard.recv_timeout(Duration::from_secs(10));
        assert_eq!(halted, Ok(Halted::Lingers(Vec::new())));
    }

    /// Less than a millisecond to wait is waited for, not taken for none.
    #[test]
    fn a_wait_for_less_than_a_millisecond_lasts_as_long() {
        let (taken, _other) = UnixStream::pair().unwrap();
        let within = Duration::from_micros(900);
        let began = Instant::now();
        assert!(!hung_up(&taken, within));
        assert!(began.elapsed() >= within, "{:?}", began.elapsed());
    }
}
