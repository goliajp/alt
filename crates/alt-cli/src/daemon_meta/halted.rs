//! A daemon stopped by the process its meta names: only where that is
//! the process which listens on the socket, so that a meta left by a
//! daemon that is gone names no process to send a signal to.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// What came of stopping the daemon that listens on a socket.
#[derive(Debug, PartialEq, Eq)]
pub enum Halted {
    /// nothing listened there: no process was sent a signal
    Gone,
    /// the process named was sent SIGTERM and has ended, and no
    /// connection to the socket is taken into a queue of its any more
    Stopped,
    /// the process that listens is not the one named: none was signalled
    Another,
    /// the process named may not be sent a signal by this one
    Denied,
    /// the process named was sent SIGTERM and goes on
    Stays,
    /// the process named is stopped by a signal: SIGTERM, which it was
    /// sent, ends it once it is continued, and it was not waited for
    Suspended,
    /// the process named was sent SIGTERM and has ended, and what it
    /// listened with still takes connections: another process holds it
    Lingers,
}

/// Sends SIGTERM to the process `named` where it is the one that listens
/// on `sock`, and waits for it to have ended and for its queue to take
/// no connection, no longer than `within` in all. The process is asked
/// of first, not the socket: a connection made to see whether one still
/// listens stays in its queue until it is taken, and what listens there
/// afterwards may be a daemon another command began. Once the process
/// has ended, what it listened with may still take a connection for a
/// moment, and hang up on it; a daemon started then would take that for
/// one that runs, and a command for one that answers in its place.
pub fn halt(sock: &Path, named: u32, within: Duration) -> Halted {
    let Ok(held) = UnixStream::connect(sock) else {
        return Halted::Gone;
    };
    if alt_os::socket::peer_process(&held).ok() != Some(named) {
        return Halted::Another;
    }
    drop(held);
    // a process that is gone by now needs no signal; one of another
    // user takes none from this one
    if let Err(refused) = alt_os::sys::kill(named as i32, alt_os::sys::SIGTERM)
        && refused.kind() == std::io::ErrorKind::PermissionDenied
    {
        return Halted::Denied;
    }
    if alt_os::process::suspended(named) {
        return Halted::Suspended;
    }
    let deadline = Instant::now() + within;
    // one that has ended is there to be sent a signal until the process
    // that started it has asked about it, and that may be long
    while !alt_os::process::ended(named) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    if !alt_os::process::ended(named) {
        return Halted::Stays;
    }
    while queued_by(sock, named) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    match queued_by(sock, named) {
        true => Halted::Lingers,
        false => Halted::Stopped,
    }
}

/// Whether a connection to `sock` may be taken into a queue of the
/// process `named`. It is made at once, so that a queue nobody takes
/// connections from and that has filled up does not keep this waiting:
/// that one is not known to be another's, and may be the named one's.
fn queued_by(sock: &Path, named: u32) -> bool {
    match alt_os::socket::connect_at_once(sock) {
        Ok(taken) => alt_os::socket::peer_process(&taken).ok() == Some(named),
        Err(refused) => refused.kind() == std::io::ErrorKind::WouldBlock,
    }
}

/// Stops the daemon that answers for `alt_dir`, of whichever build:
/// what it holds of the store in memory is about to be out of date in a
/// way it does not look for. Refused with the reason where one goes on
/// answering, or answers and its meta does not tell which process it is.
pub fn stop(alt_dir: &Path) -> Result<(), String> {
    let sock = alt_dir.join("daemon.sock");
    if UnixStream::connect(&sock).is_err() {
        return Ok(());
    }
    let Some(named) = super::process(alt_dir) else {
        return Err("it left no meta that tells which process it is".to_owned());
    };
    match halt(&sock, named, Duration::from_secs(5)) {
        Halted::Gone => Ok(()),
        Halted::Stopped => match UnixStream::connect(&sock) {
            Ok(_) => Err(format!(
                "process {named} was stopped, and another daemon answers in its place"
            )),
            Err(_) => Ok(()),
        },
        Halted::Another => Err(format!(
            "process {named}, which its meta names, is not the one that listens, and was sent \
             no signal"
        )),
        Halted::Denied => Err(format!(
            "there is no permission to send process {named} a signal"
        )),
        Halted::Stays => Err(format!("process {named} was sent SIGTERM and goes on")),
        Halted::Suspended => Err(format!(
            "process {named} is stopped by a signal, and ends once it is continued"
        )),
        Halted::Lingers => Err(format!(
            "process {named} was stopped, and what it listened with is still held by another \
             process"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_that_does_not_listen_on_the_socket_is_sent_no_signal() {
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("s");
        assert_eq!(
            halt(&sock, std::process::id(), Duration::ZERO),
            Halted::Gone
        );
        let _listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let mut other = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let within = Duration::from_millis(300);
        assert_eq!(halt(&sock, other.id(), within), Halted::Another);
        std::thread::sleep(within);
        assert!(other.try_wait().unwrap().is_none());
        other.kill().unwrap();
        other.wait().unwrap();
    }
}
