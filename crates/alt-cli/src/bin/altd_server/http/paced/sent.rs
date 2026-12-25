//! What was sent of one response, and what its peer took of it.

use std::io::{self, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use super::{Limits, Pace, Source};

/// What was sent of one response, and since when.
pub(in super::super) struct Sent {
    pace: Pace,
    /// what was written on the socket, counted from where the socket held
    /// nothing unacknowledged
    written: u64,
    /// what the peer had taken of it when the window began
    taken: u64,
}

impl Sent {
    /// The socket took `count` bytes.
    pub(super) fn wrote(&mut self, count: usize) {
        self.written += count as u64;
    }

    /// [`Pace::wait`], where what moved in a window that is over is what
    /// the peer took in it.
    pub(super) fn wait(&mut self, stream: &TcpStream, limits: &Limits) -> io::Result<Duration> {
        let held = || alt_os::socket::unacknowledged(stream);
        self.wait_at(Instant::now(), limits, held)
    }

    /// [`Sent::wait`] as at `now`, where `held` tells what the socket holds
    /// unacknowledged.
    fn wait_at(
        &mut self,
        now: Instant,
        limits: &Limits,
        held: impl FnOnce() -> io::Result<u64>,
    ) -> io::Result<Duration> {
        if now.saturating_duration_since(self.pace.since) >= limits.window {
            let taken = self.written.saturating_sub(held()?);
            self.pace.moved = taken.saturating_sub(self.taken);
            self.taken = taken;
        }
        self.pace
            .wait_at(limits, now)
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, SlowResponse))
    }
}

impl Source {
    /// What is sent of a response from here on: what the socket holds
    /// unacknowledged now went out before it.
    pub(in super::super) fn sent(&self) -> io::Result<Sent> {
        Ok(Sent {
            pace: Pace::new(false),
            written: alt_os::socket::unacknowledged(&self.stream)?,
            taken: 0,
        })
    }
}

#[derive(Debug)]
struct SlowResponse;

impl std::fmt::Display for SlowResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("peer took too little of its answer in a window")
    }
}

impl std::error::Error for SlowResponse {}

/// Reports a response abandoned by the pace check.
pub(in super::super) fn let_go(socket: &TcpStream, error: &io::Error) {
    let peer = || {
        socket
            .peer_addr()
            .map_or("a peer".into(), |at| at.to_string())
    };
    tell_slow_response(io::stderr().lock(), peer, error);
}

fn tell_slow_response(mut log: impl Write, peer: impl FnOnce() -> String, error: &io::Error) {
    if error
        .get_ref()
        .is_some_and(|cause| cause.is::<SlowResponse>())
    {
        let _ = writeln!(
            log,
            "altd-server: let go of {}, which took too little of its answer in a window",
            peer()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        grace: Duration::from_secs(20),
        window: Duration::from_secs(30),
        floor: 30 << 10,
        linger: Duration::from_secs(2),
        each: 64,
        spool: 4 << 30,
    };

    /// The end of a window of `sent`, where the socket then holds `held`
    /// unacknowledged.
    fn ended(sent: &mut Sent, held: u64) -> io::Result<Duration> {
        sent.pace.since -= LIMITS.window;
        sent.wait_at(Instant::now(), &LIMITS, || Ok(held))
    }

    /// What the socket of a response takes while its peer takes nothing is
    /// not what the peer took: the response is over at the end of the first
    /// window in which the peer took too little, however much was written.
    #[test]
    fn what_the_socket_takes_while_its_peer_reads_nothing_is_not_taken_by_the_peer() {
        let mut sent = Sent {
            pace: Pace::new(false),
            written: 0,
            taken: 0,
        };
        // the peer takes a floor of what was written: the window goes on
        sent.wrote(1 << 20);
        assert!(ended(&mut sent, (1 << 20) - LIMITS.floor).is_ok());
        // the socket's buffer grows and takes 4 MiB more; the peer takes
        // one byte too few
        sent.wrote(4 << 20);
        let held = (5 << 20) - (2 * LIMITS.floor - 1);
        let over = ended(&mut sent, held).unwrap_err();
        assert_eq!(over.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn only_the_pace_check_explains_a_slow_response() {
        let mut sent = Sent {
            pace: Pace::new(false),
            written: 0,
            taken: 0,
        };
        let timeout = ended(&mut sent, 0).unwrap_err();
        let peer = || "test peer".to_owned();
        let mut log = Vec::new();
        for kind in [io::ErrorKind::BrokenPipe, io::ErrorKind::TimedOut] {
            tell_slow_response(&mut log, peer, &kind.into());
        }
        assert!(log.is_empty());
        tell_slow_response(&mut log, peer, &timeout);
        assert_eq!(
            log,
            b"altd-server: let go of test peer, which took too little of its answer in a window\n"
        );
        let closed_to_writes = std::fs::File::open("/dev/null").unwrap();
        tell_slow_response(closed_to_writes, peer, &timeout);
    }

    /// What the socket held unacknowledged when the response began went out
    /// before it: where that is still held, it is not counted against what
    /// the peer took of the response.
    #[test]
    fn what_a_socket_holds_when_a_response_begins_is_not_counted_against_it() {
        let mut sent = Sent {
            pace: Pace::new(false),
            written: 100,
            taken: 0,
        };
        // the peer takes a floor of the response, and not the 100 bytes
        sent.wrote(LIMITS.floor as usize);
        assert!(ended(&mut sent, 100).is_ok());
    }
}
