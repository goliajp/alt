//! How long a daemon waits for what it is asked before it ends. Its time
//! runs from what a client last said on a connection: one that connects
//! and says nothing, as a client does that finds another repository's
//! daemon in the place of its own, keeps no daemon from ending.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The time a daemon has left to wait for its clients.
pub struct Idle {
    window: Duration,
    began: Instant,
    /// the nanoseconds after `began` at which a client last said anything
    heard: AtomicU64,
}

impl Idle {
    /// A daemon that ends once nothing was said to it for `window`.
    pub fn new(window: Duration) -> Self {
        Idle {
            window,
            began: Instant::now(),
            heard: AtomicU64::new(0),
        }
    }

    /// Something was said to the daemon now.
    fn heard(&self) {
        let now = self.began.elapsed().as_nanos();
        self.heard
            .fetch_max(u64::try_from(now).unwrap_or(u64::MAX), Ordering::Relaxed);
    }

    /// How much of the window is left since something was last said.
    fn left(&self) -> Duration {
        let heard = Duration::from_nanos(self.heard.load(Ordering::Relaxed));
        let since = self.began.elapsed().saturating_sub(heard);
        self.window.saturating_sub(since)
    }

    /// `stream`, read through this, so that what is said on it counts.
    pub fn heeding<'s>(&'s self, stream: &'s mut UnixStream) -> Heeded<'s> {
        Heeded(self, stream)
    }

    /// The next connection to `listener`, or `None` once nothing was said
    /// for the whole window while nothing is `busy`. Where something is,
    /// the daemon waits another whole window before it asks again.
    pub fn next(
        &self,
        listener: &UnixListener,
        busy: impl Fn() -> bool,
    ) -> io::Result<Option<UnixStream>> {
        loop {
            let left = match self.left() {
                left if !left.is_zero() => left,
                _ if busy() => self.window,
                _ => return Ok(None),
            };
            if let Some(stream) = accepted(listener, left)? {
                return Ok(Some(stream));
            }
        }
    }
}

/// A connection whose reads count as something said to the daemon.
pub struct Heeded<'s>(&'s Idle, &'s mut UnixStream);

impl Read for Heeded<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.1.read(buf)?;
        if read > 0 {
            self.0.heard();
        }
        Ok(read)
    }
}

impl Write for Heeded<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.1.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.1.flush()
    }
}

/// The next connection to `listener` within `within`, or `None`. `poll`
/// gives a deadline, which a blocking `accept` does not.
fn accepted(listener: &UnixListener, within: Duration) -> io::Result<Option<UnixStream>> {
    // rounded up, so that what is left of a millisecond is not polled for
    // again and again
    let ms = within.as_nanos().div_ceil(1_000_000);
    let ms = i32::try_from(ms).unwrap_or(i32::MAX);
    loop {
        let mut fds = [alt_os::sys::pollfd {
            fd: listener.as_raw_fd(),
            events: alt_os::sys::POLLIN,
            revents: 0,
        }];
        // SAFETY: one pollfd that lives for the call
        let rc = unsafe { alt_os::sys::poll(fds.as_mut_ptr(), 1, ms) };
        match rc {
            0 => return Ok(None),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes connections until the daemon would end, and how long that was.
    fn served(idle: &Idle, listener: &UnixListener) -> Duration {
        let began = Instant::now();
        while let Some(mut stream) = idle.next(listener, || false).unwrap() {
            let mut said = [0; 1];
            let _ = idle.heeding(&mut stream).read(&mut said);
        }
        began.elapsed()
    }

    /// Connects to `sock` every 20 milliseconds for `long`, saying `said`.
    fn connecting(sock: &std::path::Path, said: &'static [u8], long: Duration) {
        let sock = sock.to_owned();
        std::thread::spawn(move || {
            let began = Instant::now();
            while began.elapsed() < long {
                // the test is over once nobody listens
                let Ok(mut stream) = UnixStream::connect(&sock) else {
                    return;
                };
                let _ = stream.write_all(said);
                drop(stream);
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }

    #[test]
    fn connections_on_which_nothing_is_said_keep_no_daemon_from_ending() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let sock = tmp.path().join("s");
        let listener = UnixListener::bind(&sock).unwrap();
        let idle = Idle::new(Duration::from_millis(300));
        connecting(&sock, b"", Duration::from_secs(5));
        let lasted = served(&idle, &listener);
        assert!(lasted < Duration::from_secs(3), "{lasted:?}");
    }

    #[test]
    fn what_is_said_keeps_a_daemon_waiting_for_more() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let sock = tmp.path().join("s");
        let listener = UnixListener::bind(&sock).unwrap();
        let idle = Idle::new(Duration::from_secs(1));
        connecting(&sock, b"x", Duration::from_secs(2));
        let lasted = served(&idle, &listener);
        assert!(lasted >= Duration::from_secs(2), "{lasted:?}");
    }
}
