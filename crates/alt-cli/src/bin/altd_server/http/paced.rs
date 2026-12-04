//! A connection read and written for as long as its peer goes on.
//!
//! Each thing a peer does has a time of its own, counted from when the
//! server turns to it, never from when the peer could have begun:
//!
//! - the head of a request has `grace`, whole;
//! - a body and a response have no time in all. They are gone on with
//!   while they move: in each [`Limits::window`] that passes, no fewer
//!   than [`Limits::floor`] bytes. A peer on a slow line is as slow as its
//!   line and is not let go of for it; one that stalls, or lets through a
//!   byte now and then, is, within two windows of when its side of the
//!   connection stops taking what is sent.
//!
//! What moves of a body is what the body has: the lines around the chunks
//! of one sent in chunks are not it, and a peer that sends much of those
//! around little else has moved little. What moves of a response is what
//! the peer took: what was written less what the socket still holds
//! unacknowledged. The buffer of the socket takes what is written whether
//! the peer reads or not, and grows as the connection goes; going by the
//! writes alone, the room it found after the peer stopped would keep a
//! peer that takes nothing for a window longer. What the peer's side takes
//! in after the peer stopped reading, its buffer being let grow, is
//! acknowledged and counts: nothing tells it apart from reading.
//!
//! What a slow peer keeps is its connection and the thread of it, never
//! a worker: see [`super`] for what bounds those.
//!
//! The socket of a connection does not block, and each wait on it is for
//! the time left of the window: a read or a write with a timeout of the
//! socket waits longer than that on macOS.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use alt_os::socket::{Ready, ready};

/// What peers are given.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// for the head of a request
    pub(crate) grace: Duration,
    /// the time in which a body or a response has to move
    pub(crate) window: Duration,
    /// the bytes it has to move in that time
    pub(crate) floor: u64,
    /// for what a peer still sends on a connection that is being ended
    pub(crate) linger: Duration,
    /// the connections one address may have open at once; one of this
    /// host has no limit, a proxy in front of the server being one
    pub(crate) each: usize,
    /// the bytes of bodies received and not yet let go of by their
    /// requests, all together
    pub(crate) spool: u64,
}

/// How a peer does at what it is doing now.
struct Pace {
    /// when the window began
    since: Instant,
    /// what moved in it
    moved: u64,
    /// the head of a request: all of it within the grace
    flat: bool,
}

impl Pace {
    fn new(flat: bool) -> Self {
        Pace {
            since: Instant::now(),
            moved: 0,
            flat,
        }
    }

    /// The longest the next read or write may wait: to the end of the
    /// window, where what moved in it is looked at.
    fn wait(&mut self, limits: &Limits) -> io::Result<Duration> {
        self.wait_at(limits, Instant::now())
    }

    /// [`Pace::wait`] as at `now`.
    fn wait_at(&mut self, limits: &Limits, now: Instant) -> io::Result<Duration> {
        let whole = if self.flat {
            limits.grace
        } else {
            limits.window
        };
        if now.saturating_duration_since(self.since) >= whole {
            if self.flat || self.moved < limits.floor {
                return Err(io::ErrorKind::TimedOut.into());
            }
            *self = Pace {
                since: now,
                moved: 0,
                flat: false,
            };
        }
        Ok(whole
            .saturating_sub(now.saturating_duration_since(self.since))
            .max(Duration::from_millis(1)))
    }
}

/// Whether `error` is that of a wait, a read or a write that is to be made
/// again: a wait that took its time, one a signal broke into, or a read or a
/// write that found nothing to do after all.
fn again(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

/// The bytes a peer sends: those read ahead of where the request is, then
/// the connection.
pub(crate) struct Source {
    /// what counts the socket among the files of the connections: let go
    /// of before the socket is closed
    pub(super) counted: Option<Box<dyn Send>>,
    stream: TcpStream,
    held: Vec<u8>,
    at: usize,
    limits: Limits,
    pace: Pace,
    /// the bytes that may still be taken of the body being read
    budget: u64,
    /// the bytes taken of it, the lines around its chunks among them
    spent: u64,
    /// what the request being read is counted under; none for this host
    pub(super) from: Option<std::net::IpAddr>,
}

impl Source {
    /// Reads and writes `stream`, which is made not to block.
    pub(super) fn new(
        stream: TcpStream,
        limits: Limits,
        from: Option<std::net::IpAddr>,
    ) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        Ok(Source {
            counted: None,
            stream,
            held: Vec::new(),
            at: 0,
            limits,
            pace: Pace::new(true),
            budget: u64::MAX,
            spent: 0,
            from,
        })
    }

    /// What is read from here on is the head of a request.
    pub(super) fn begin_head(&mut self) {
        self.pace = Pace::new(true);
        self.budget = u64::MAX;
    }

    /// What is read from here on is a body, of `most` bytes on the wire
    /// at most.
    pub(super) fn begin_body(&mut self, most: u64) {
        self.pace = Pace::new(false);
        self.budget = most;
        self.spent = 0;
    }
    pub(super) fn spent(&self) -> u64 {
        self.spent
    }

    /// Takes `count` bytes off what the body may still have.
    fn spend(&mut self, count: usize) -> io::Result<()> {
        let left = self.budget.checked_sub(count as u64);
        self.budget = left.ok_or(io::ErrorKind::FileTooLarge)?;
        self.spent += count as u64;
        Ok(())
    }

    /// The bytes read and not yet taken.
    pub(super) fn ahead(&self) -> &[u8] {
        &self.held[self.at..]
    }

    pub(super) fn take(&mut self, count: usize) {
        self.at += count;
    }

    /// Reads more of what the peer sends behind what is held. The count,
    /// zero where the peer sends no more.
    pub(super) fn more(&mut self) -> io::Result<usize> {
        if self.at > 0 {
            self.held.drain(..self.at);
            self.at = 0;
        }
        let limits = self.limits;
        let had = self.held.len();
        // a read that waited to the end of a window is no end: what
        // moved in the window is looked at, and the next begins
        loop {
            let wait = self.pace.wait(&limits)?;
            let read = ready(&self.stream, Ready::Read, wait).and_then(|()| {
                self.held.resize(had + 16 * 1024, 0);
                let read = self.stream.read(&mut self.held[had..]);
                self.held.truncate(had + *read.as_ref().unwrap_or(&0));
                read
            });
            match read {
                Err(error) if again(&error) => {}
                read => return read,
            }
        }
    }

    /// One byte, or the end of what the peer sends as an error.
    pub(super) fn byte(&mut self) -> io::Result<u8> {
        if self.ahead().is_empty() && self.more()? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.spend(1)?;
        self.at += 1;
        Ok(self.held[self.at - 1])
    }

    /// Sends `bytes`, each write within the time the peer has to take it.
    pub(super) fn send(&mut self, sent: &mut Sent, bytes: &[u8]) -> io::Result<()> {
        let mut rest = bytes;
        while !rest.is_empty() {
            let wait = sent.wait(&self.stream, &self.limits)?;
            let wrote = ready(&self.stream, Ready::Write, wait);
            let wrote = match wrote.and_then(|()| self.stream.write(rest)) {
                Err(error) if again(&error) => continue,
                wrote => wrote?,
            };
            if wrote == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            sent.wrote(wrote);
            rest = &rest[wrote..];
        }
        Ok(())
    }

    /// Ends the connection so that the peer reads what was sent: nothing
    /// more is sent, and what the peer still sends is taken for a moment
    /// instead of being answered with a reset. The thread of the
    /// connection does this, as the worker processes of nginx do for a
    /// connection they close lingering; no worker here waits for it.
    pub(super) fn close(mut self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Write);
        let until = Instant::now() + self.limits.linger;
        let mut taken = [0u8; 16 * 1024];
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            if left.is_zero() {
                break;
            }
            let read = ready(&self.stream, Ready::Read, left);
            match read.and_then(|()| self.stream.read(&mut taken)) {
                Ok(read) if read > 0 => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                _ => break,
            }
        }
    }
}

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.ahead().is_empty() && self.more()? == 0 {
            return Ok(0);
        }
        let count = buf.len().min(self.ahead().len());
        self.spend(count)?;
        self.pace.moved += count as u64;
        buf[..count].copy_from_slice(&self.ahead()[..count]);
        self.at += count;
        Ok(count)
    }
}

mod sent;
pub(super) use sent::{Sent, let_go};

#[cfg(test)]
mod tests;
