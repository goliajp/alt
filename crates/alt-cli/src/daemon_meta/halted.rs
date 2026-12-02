//! A daemon stopped by the process its meta names: only where that is
//! the process which listens on the socket, so that a meta left by a
//! daemon that is gone names no process to send a signal to.

use std::path::Path;
use std::time::{Duration, Instant};

use super::{Reached, reach};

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
    /// what listens takes no connection ([`Reached::Full`]): which
    /// process it is is not known, and none was signalled
    Full,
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
/// No connection here waits for room in a queue that is full.
pub fn halt(sock: &Path, named: u32, within: Duration) -> Halted {
    let held = match reach(sock) {
        Reached::Taken(held) => held,
        Reached::Full => return Halted::Full,
        Reached::Nobody => return Halted::Gone,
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
/// On macOS the process a connection tells is the one that last took a
/// connection from the queue, not the one that listens: a queue that
/// is not the named one's is known there only by the lock of a daemon
/// that holds it.
fn queued_by(sock: &Path, named: u32) -> bool {
    match reach(sock) {
        Reached::Taken(taken) => {
            let told = alt_os::socket::peer_process(&taken).ok() == Some(named);
            told || (cfg!(target_os = "macos") && !super::owned(sock))
        }
        Reached::Full => true,
        Reached::Nobody => false,
    }
}

/// Stops the daemon that answers for `alt_dir`, of whichever build:
/// what it holds of the store in memory is about to be out of date in a
/// way it does not look for. Refused with the reason where one goes on
/// answering, or answers and its meta does not tell which process it is,
/// or takes no connection, its queue being full.
pub fn stop(alt_dir: &Path) -> Result<(), String> {
    let sock = alt_dir.join("daemon.sock");
    // one that is full is not gone: what listens is not known
    let listens = |sock: &Path| !matches!(reach(sock), Reached::Nobody);
    if !listens(&sock) {
        return Ok(());
    }
    let Some(named) = super::process(alt_dir) else {
        return Err("it left no meta that tells which process it is".to_owned());
    };
    match halt(&sock, named, Duration::from_secs(5)) {
        Halted::Gone => Ok(()),
        Halted::Stopped if listens(&sock) => Err(format!(
            "process {named} was stopped, and another daemon answers in its place"
        )),
        Halted::Stopped => Ok(()),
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
        Halted::Full => Err(
            "what listens on its socket takes no connection, its queue being full, and was sent \
             no signal"
                .to_owned(),
        ),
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

    /// What listens with a queue that is full is not waited for, and no
    /// process is sent a signal for it, nor taken for gone: on Linux the
    /// queue tells it, on macOS the lock it holds.
    #[test]
    fn what_listens_with_a_full_queue_is_not_waited_for_nor_sent_a_signal() {
        use crate::daemon_meta::tests::{bounded, full};
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("daemon.sock");
        let _full = full(&sock);
        let mut named = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let meta = format!("{}\n/another/altd\n1\n1\n\n\n", named.id());
        std::fs::write(dir.path().join("daemon.meta"), meta).unwrap();
        let (at, pid) = (sock.clone(), named.id());
        let halted = bounded(move || halt(&at, pid, Duration::from_secs(5)));
        let alt_dir = dir.path().to_owned();
        let stopped = bounded(move || stop(&alt_dir));
        assert_eq!(halted, Halted::Full);
        let full = "what listens on its socket takes no connection, its queue being full, and was \
                    sent no signal";
        assert_eq!(stopped, Err(full.to_owned()));
        assert!(named.try_wait().unwrap().is_none());
        named.kill().unwrap();
        named.wait().unwrap();
    }
}
