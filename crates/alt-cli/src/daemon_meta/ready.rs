//! How a daemon tells the process that started it that it listens, and
//! how long that process waits for it.
//!
//! The process hands the daemon the end of a pipe that is written to and
//! names it in [`READY`]. The daemon writes a byte there once its socket
//! listens in place, and closes it: the process wakes up on that byte, or
//! on the end of the pipe, which comes as well when the daemon is gone
//! without a word. It waits for as long as the daemon has spent less than
//! [`STARTS_WITHIN`] of processor time, so that a daemon that is given
//! little of the processor is not taken for one that hangs; and for
//! [`GUARD`] at most, for one that hangs without spending any.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::time::{Duration, Instant};

/// The variable that names the descriptor of the pipe to a daemon.
pub const READY: &str = "ALT_DAEMON_READY_FD";

/// The processor time a daemon is given to start and say what it is.
const STARTS_WITHIN: Duration = Duration::from_secs(5);

/// How long a daemon is waited for at most, whatever it spent: to say
/// that it listens, and to stop ([`halt`](super::halt)).
pub const GUARD: Duration = Duration::from_secs(120);

/// How often the time a daemon spent is looked at.
const SLICE: Duration = Duration::from_millis(100);

/// How long a daemon is waited for.
pub enum Patience {
    /// until this moment
    Until(Instant),
    /// for as long as the process, which was started then, has spent
    /// less than [`STARTS_WITHIN`], and no longer than [`GUARD`]
    Started { process: u32, began: Instant },
}

impl Patience {
    /// For the daemon `process` that was started now.
    pub fn started(process: u32) -> Patience {
        let began = Instant::now();
        Patience::Started { process, began }
    }

    /// How long to wait before this is asked again; `None` once there
    /// is no more patience.
    pub fn next(&self) -> Option<Duration> {
        match self {
            Patience::Until(until) => {
                let left = until.saturating_duration_since(Instant::now());
                (!left.is_zero()).then_some(left)
            }
            Patience::Started { process, began } => {
                let waited = began.elapsed();
                // one whose time cannot be asked about is given as much
                // of the clock instead
                let spent = alt_os::process::cpu_time(*process).unwrap_or(waited);
                let left = GUARD.saturating_sub(waited);
                (spent < STARTS_WITHIN && !left.is_zero()).then(|| left.min(SLICE))
            }
        }
    }
}

/// The end of the pipe a daemon tells on, as it was handed down.
pub struct Ready(Option<File>);

const F_GETFD: alt_os::sys::c_int = 1;

impl Ready {
    /// Takes the pipe [`READY`] names out of the environment, and keeps
    /// it from the programs this process starts. To be called before
    /// this process starts a thread. A descriptor that is not open, or
    /// is not a pipe, is left as it is.
    pub fn taken() -> Ready {
        let named = std::env::var(READY)
            .ok()
            .and_then(|fd| fd.parse::<RawFd>().ok());
        // SAFETY: no other thread runs yet to read the environment
        unsafe { std::env::remove_var(READY) };
        let Some(fd) = named.filter(|fd| *fd > 2) else {
            return Ready(None);
        };
        // SAFETY: fcntl takes no pointers; it fails for a closed descriptor
        if unsafe { alt_os::sys::fcntl(fd, F_GETFD) } == -1 {
            return Ready(None);
        }
        // SAFETY: the descriptor is open, and owned here from now on
        // where it is a pipe; given back untouched where it is not
        let file = unsafe { File::from_raw_fd(fd) };
        use std::os::unix::fs::FileTypeExt;
        if !file.metadata().is_ok_and(|meta| meta.file_type().is_fifo()) {
            let _ = std::os::fd::IntoRawFd::into_raw_fd(file);
            return Ready(None);
        }
        // SAFETY: fcntl takes no pointers
        unsafe { alt_os::sys::fcntl(fd, alt_os::sys::F_SETFD, alt_os::sys::FD_CLOEXEC) };
        Ready(Some(file))
    }

    /// Tells the process that started this one that it listens.
    pub fn say(self) {
        if let Some(mut pipe) = self.0 {
            let _ = pipe.write_all(b"l");
        }
    }
}

/// What came of waiting for a daemon to say that it listens.
pub enum Came {
    /// it said so
    Ready,
    /// it is gone without having said so
    Gone,
    /// there was no more patience for it
    Spent,
}

/// Waits on `said`, the end of the pipe a daemon tells on, for as long
/// as there is `patience`. A daemon of a build that tells nothing there
/// listens once `listens` says so, which is asked each time the time
/// it spent is.
pub fn awaited(
    said: &mut (impl Read + AsRawFd),
    patience: &Patience,
    listens: impl Fn() -> bool,
) -> Came {
    loop {
        let Some(slice) = patience.next() else {
            return Came::Spent;
        };
        let mut fds = [alt_os::sys::pollfd {
            fd: said.as_raw_fd(),
            events: alt_os::sys::POLLIN,
            revents: 0,
        }];
        let ms = i32::try_from(slice.as_millis().max(1)).unwrap_or(i32::MAX);
        // SAFETY: the array is as long as it is said to be
        if unsafe { alt_os::sys::poll(fds.as_mut_ptr(), 1, ms) } > 0 {
            let mut byte = [0u8];
            match said.read(&mut byte) {
                Ok(1) => return Came::Ready,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                _ => return Came::Gone,
            }
        }
        if listens() {
            return Came::Ready;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soon() -> Patience {
        Patience::Until(Instant::now() + Duration::from_secs(10))
    }

    #[test]
    fn the_byte_a_daemon_writes_is_its_word_that_it_listens() {
        let (mut said, mut tell) = std::io::pipe().unwrap();
        tell.write_all(b"l").unwrap();
        assert!(matches!(awaited(&mut said, &soon(), || false), Came::Ready));
    }

    #[test]
    fn a_pipe_that_ends_without_a_word_is_a_daemon_gone() {
        let (mut said, tell) = std::io::pipe().unwrap();
        drop(tell);
        assert!(matches!(awaited(&mut said, &soon(), || false), Came::Gone));
    }

    #[test]
    fn a_daemon_that_says_nothing_is_waited_for_until_it_listens_or_patience_ends() {
        let (mut said, _tell) = std::io::pipe().unwrap();
        assert!(matches!(awaited(&mut said, &soon(), || true), Came::Ready));
        let over = Patience::Until(Instant::now());
        assert!(matches!(awaited(&mut said, &over, || false), Came::Spent));
    }

    /// A daemon that spends nothing is waited for, a slice at a time.
    #[test]
    fn a_started_daemon_that_spends_nothing_is_waited_for() {
        let mut sleeping = alt_os::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let patience = Patience::started(sleeping.id());
        std::thread::sleep(Duration::from_millis(200));
        assert!(patience.next().is_some_and(|slice| slice <= SLICE));
        sleeping.kill().unwrap();
        sleeping.wait().unwrap();
    }
}
