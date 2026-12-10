//! Asking the daemon on a socket what it is.

use std::io::ErrorKind::{TimedOut, WouldBlock};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use super::{Daemon, HELLO, Patience, Reached, reach, told};

/// What came of asking the daemon on a socket what it is.
pub enum Greeted {
    /// a connection to a daemon that said it is [`Daemon::Ours`], and is
    /// the process it was to be
    Ours(UnixStream),
    /// a daemon answers there that said anything else, or hung up, or
    /// another process than the one it was to be
    Other,
    /// one listens there that did not say what it is in the time given,
    /// or that takes no connection ([`Reached::Full`])
    Mute,
    /// nothing listens there
    Silent,
}

/// A stream read for as long as there is patience for it: a read that
/// would go on past it fails, however many reads came before.
struct Patient<'s>(&'s UnixStream, &'s Patience);

impl std::io::Read for Patient<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let Some(slice) = self.1.next() else {
                return Err(TimedOut.into());
            };
            self.0.set_read_timeout(Some(slice))?;
            match (&mut &*self.0).read(buf) {
                Err(e) if matches!(e.kind(), TimedOut | WouldBlock) => {}
                read => return read,
            }
        }
    }
}

/// Connects to the daemon on `sock` and asks it what it is, waiting no
/// longer than `within`, all told, for it to have said. The connection
/// does not wait for room in a queue that is full. Where `alt_dir` is
/// given, one that says it is [`Daemon::Ours`] is that only where it is
/// the process `daemon.meta` there names once it has said so: where the
/// socket is bound away from its name, the daemon of a repository that
/// was at the same path before listens there until it ends.
pub fn greet(sock: &Path, alt_dir: Option<&Path>, within: Duration) -> Greeted {
    let patience = Patience::Until(Instant::now() + within);
    greeted(sock, alt_dir, &patience, alt_dir.and_then(super::process))
}

/// Asks the daemon on `sock` what it is, where it is the process
/// `started`, which this one started and which said it listens: for as
/// long as that has not spent the time a daemon is given to start. It
/// is told apart as [`greet`] tells it, by the meta under `alt_dir`.
pub fn greet_started(sock: &Path, alt_dir: &Path, started: u32) -> Greeted {
    greeted(
        sock,
        Some(alt_dir),
        &Patience::started(started),
        Some(started),
    )
}

/// [`greet`], where the process `expected` is the one taken to be this
/// repository's daemon before it is asked.
fn greeted(
    sock: &Path,
    alt_dir: Option<&Path>,
    patience: &Patience,
    expected: Option<u32>,
) -> Greeted {
    let mut stream = match reach(sock) {
        Reached::Taken(stream) => stream,
        Reached::Full => return Greeted::Mute,
        Reached::Nobody => return Greeted::Silent,
    };
    if expected.is_some_and(|expected| stranger(sock, &stream, expected)) {
        return Greeted::Other;
    }
    let said = (|| {
        crate::daemon::write_frame(&mut stream, HELLO)?;
        let said = crate::daemon::read_frame(&mut Patient(&stream, patience))?;
        stream.set_read_timeout(None)?;
        Ok::<_, std::io::Error>(String::from_utf8(said).ok())
    })();
    // a daemon writes its meta before it answers anyone
    let answered = alt_os::socket::peer_process(&stream).ok();
    let named = alt_dir.map(super::process);
    let served = sock.parent().unwrap_or(sock);
    match said.map(|said| said.map(|said| told(&said, served))) {
        Ok(Some(Daemon::Ours))
            if named.is_none_or(|named| named.is_some() && named == answered) =>
        {
            Greeted::Ours(stream)
        }
        Err(e) if matches!(e.kind(), TimedOut | WouldBlock) => Greeted::Mute,
        _ => Greeted::Other,
    }
}

/// Whether the daemon that took `stream` is plainly not this repository's,
/// with no word asked of it: where the socket is bound away from its name,
/// another process than `named`, while that runs on. A daemon a client
/// asks what it is waits for it the longer before it ends, where another
/// repository's daemon listens in the place of this one's and is to end.
fn stranger(sock: &Path, stream: &UnixStream, named: u32) -> bool {
    super::address::away(sock)
        && alt_os::socket::peer_process(stream).ok() != Some(named)
        && !alt_os::process::ended(named)
}
