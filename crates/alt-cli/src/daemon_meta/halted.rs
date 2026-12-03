//! A daemon stopped by the process its meta names: only where that is
//! the process which listens on the socket, so that a meta left by a
//! daemon that is gone names no process to send a signal to.

use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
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
    /// the process named was sent SIGTERM and goes on: it discards the
    /// signal, or had not ended when there was no more time, or has not
    /// taken the one it was sent before
    Stays,
    /// the process named is stopped, by a signal or by a process that
    /// traces it: SIGTERM, which it was sent, ends it once it is
    /// continued, and it was not waited for
    Suspended,
    /// the process named was sent SIGTERM and has ended, and what it
    /// listened with still takes connections when there was no more
    /// time: held by these processes, which are all that were found to
    /// hold it, and none may be
    Lingers(Vec<u32>),
    /// what listens takes no connection ([`Reached::Full`]): which
    /// process it is is not known, and none was signalled
    Full,
    /// the process named was sent SIGTERM, and its end could not be
    /// waited for, for this reason
    Unwatched(String),
}

/// Sends SIGTERM to the process `named` where it is the one that listens
/// on `sock`, and waits for it to have ended and for its queue to take
/// no connection, no longer than `within` in all. The process is asked
/// of first, not the socket: a connection made to see whether one still
/// listens stays in its queue until it is taken, and what listens there
/// afterwards may be a daemon another command began. Once the process
/// has ended, what it listened with may still take a connection for a
/// while, and hang up on it, where another process holds it too; a
/// daemon started then would take that for one that runs, and a command
/// for one that answers in its place.
///
/// Each wait is for what the system tells of: the end of the process,
/// the end of a connection that was taken into the queue, and the lock
/// beside the socket let go of. None is for a time on the clock, which a
/// process given little of the processor may take any amount of; and
/// `within` is only there for one that hangs. A process that discards
/// SIGTERM is not waited for. No connection here waits for room in a
/// queue that is full, and no more than one at a time waits in a queue.
/// A process that was sent SIGTERM before and has not taken it is not
/// waited for again.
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
    let until = Instant::now() + within;
    // watched before it is signalled, so that its end is told of however
    // soon it comes
    let exit = alt_os::process::Exit::watch(named);
    // sent SIGTERM before, by a command that waited for it as long as it
    // could, and taken by none of its threads since: it is not waited for
    // again, nor sent another
    let told = alt_os::process::pending(named, alt_os::sys::SIGTERM);
    // one of another user takes none from this one
    if let Err(refused) = signalled(&exit, named, told)
        && refused.kind() == std::io::ErrorKind::PermissionDenied
    {
        return Halted::Denied;
    }
    if alt_os::process::suspended(named) {
        return Halted::Suspended;
    }
    let left = || until.saturating_duration_since(Instant::now());
    match exit {
        Err(e) => return Halted::Unwatched(alt_os::sys::error_text(&e)),
        Ok(None) => {}
        Ok(Some(_)) if told || alt_os::process::ignores(named, alt_os::sys::SIGTERM) => {
            return Halted::Stays;
        }
        Ok(Some(exit)) => match exit.wait(left()) {
            Err(e) => return Halted::Unwatched(alt_os::sys::error_text(&e)),
            Ok(false) => return Halted::Stays,
            Ok(true) => {}
        },
    }
    queue_gone(sock, named, until)
}

/// Sends SIGTERM to the process `named`, watched by `exit`, unless it was
/// `told` already. Where the watch is a descriptor of the process, the
/// signal goes by it, to that process or none; by the number elsewhere,
/// which reaches another process should this one end, be asked about by
/// its parent and its number be given to that other in the moment since
/// it was found to listen. A process that is gone by now needs no signal.
fn signalled(
    exit: &std::io::Result<Option<alt_os::process::Exit>>,
    named: u32,
    told: bool,
) -> std::io::Result<()> {
    match exit {
        _ if told => Ok(()),
        Ok(Some(exit)) => exit.signal(alt_os::sys::SIGTERM),
        Ok(None) => Ok(()),
        Err(_) => alt_os::sys::kill(named as i32, alt_os::sys::SIGTERM),
    }
}

/// Waits for what the process `named`, which has ended, listened with at
/// `sock` to take no connection, no longer than `until`.
fn queue_gone(sock: &Path, named: u32, until: Instant) -> Halted {
    let left = || until.saturating_duration_since(Instant::now());
    loop {
        match reach(sock) {
            Reached::Nobody => return Halted::Stopped,
            Reached::Taken(taken) if !queued_by(&taken, sock, named) => return Halted::Stopped,
            // woken when the queue is gone, or the connection was taken
            // from it and hung up on: it is asked again then
            Reached::Taken(taken) => {
                if !hung_up(&taken, left()) {
                    return Halted::Lingers(holders(sock, named));
                }
            }
            // a process that holds the queue and the lock too lets go of
            // both as it ends; with none to wait for, it is not known
            // when the queue goes
            Reached::Full => {
                if !super::owned::let_go(sock, left()) {
                    return Halted::Lingers(holders(sock, named));
                }
            }
        }
    }
}

/// Whether the connection `taken` to `sock` was taken into a queue of
/// the process `named`, which has ended. On macOS the process a
/// connection tells is the one that last took a connection from the
/// queue, not the one that listens: a queue that is not the named one's
/// is known there only by the lock of a daemon that holds it.
fn queued_by(taken: &UnixStream, sock: &Path, named: u32) -> bool {
    let told = alt_os::socket::peer_process(taken).ok() == Some(named);
    told || (cfg!(target_os = "macos") && !super::owned(sock))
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
        let ms = i32::try_from(left.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: the array is as long as it is said to be
        match unsafe { alt_os::sys::poll(fds.as_mut_ptr(), 1, ms) } {
            0 => return false,
            -1 if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => {}
            _ => return true,
        }
    }
}

/// The processes other than `named` that hold what listened at `sock`:
/// it was bound there, or beside it by the name [`listen`](super::listen)
/// gives it before it is renamed into place.
fn holders(sock: &Path, named: u32) -> Vec<u32> {
    let made = super::owned::made_at(sock, named);
    let mut found = alt_os::socket::listening_at(&[sock, &made]);
    found.retain(|holder| *holder != named);
    found
}

/// Who holds what a daemon listened with, as [`Halted::Lingers`] has it.
pub fn held_by(holders: &[u32]) -> String {
    let named: Vec<String> = holders.iter().map(u32::to_string).collect();
    match named.as_slice() {
        [] => "a process that could not be found".to_owned(),
        [one] => format!("process {one}"),
        many => format!("processes {}", many.join(", ")),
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
    match halt(&sock, named, super::GUARD) {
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
        Halted::Lingers(holders) => Err(format!(
            "process {named} was stopped, and what it listened with is still held by {}",
            held_by(&holders)
        )),
        Halted::Full => Err(
            "what listens on its socket takes no connection, its queue being full, and was sent \
             no signal"
                .to_owned(),
        ),
        Halted::Unwatched(why) => Err(format!(
            "process {named} was sent SIGTERM, and its end could not be waited for: {why}"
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
