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
/// does not wait for room in a queue that is full. Where it is to be the
/// process `named`, as `daemon.meta` names it, one that is not answers
/// as another's: where the socket is bound away from its name, the
/// daemon of a repository that was at the same path before listens
/// there until it ends.
pub fn greet(sock: &Path, named: Option<u32>, within: Duration) -> Greeted {
    greeted(sock, named, &Patience::Until(Instant::now() + within))
}

/// Asks the daemon on `sock` what it is, where it is the process
/// `started`, which this one started and which said it listens: for as
/// long as that has not spent the time a daemon is given to start.
pub fn greet_started(sock: &Path, started: u32) -> Greeted {
    greeted(sock, Some(started), &Patience::started(started))
}

fn greeted(sock: &Path, named: Option<u32>, patience: &Patience) -> Greeted {
    let mut stream = match reach(sock) {
        Reached::Taken(stream) => stream,
        Reached::Full => return Greeted::Mute,
        Reached::Nobody => return Greeted::Silent,
    };
    let said = (|| {
        crate::daemon::write_frame(&mut stream, HELLO)?;
        let said = crate::daemon::read_frame(&mut Patient(&stream, patience))?;
        stream.set_read_timeout(None)?;
        Ok::<_, std::io::Error>(String::from_utf8(said).ok())
    })();
    let answered = alt_os::socket::peer_process(&stream).ok();
    match said.map(|said| said.map(|said| told(&said))) {
        Ok(Some(Daemon::Ours)) if named.is_none_or(|named| answered == Some(named)) => {
            Greeted::Ours(stream)
        }
        Err(e) if matches!(e.kind(), TimedOut | WouldBlock) => Greeted::Mute,
        _ => Greeted::Other,
    }
}
