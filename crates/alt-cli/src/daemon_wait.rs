//! How the daemon waits for the next connection, and for how long before
//! it ends.

use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};

/// Exit when no request arrives within this window (overridable via
/// `ALT_DAEMON_IDLE_MS`, mainly for tests).
const DEFAULT_IDLE_MS: i32 = 10 * 60 * 1000;

/// How long to wait for a request before exiting.
pub fn idle_ms() -> i32 {
    std::env::var("ALT_DAEMON_IDLE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_IDLE_MS)
}

/// Blocks for the next connection up to `timeout_ms`, returning `None` on
/// timeout. `poll` gives both full responsiveness and an idle deadline,
/// where a blocking `accept` would give no deadline.
pub fn accept_with_timeout(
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
