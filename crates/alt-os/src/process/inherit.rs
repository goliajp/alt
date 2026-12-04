//! A program started while another thread makes a socket gets none of
//! the descriptors of this process: one closed here is closed.

use super::{Child, Command, Stdio};
use crate::socket::{connect_at_once, peer_closed};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Starts short programs, a few at a time, until `stop` is set.
fn start_programs(stop: &AtomicBool) {
    let mut running: Vec<Child> = Vec::new();
    while !stop.load(Relaxed) {
        running.retain_mut(|child| child.try_wait().unwrap().is_none());
        if running.len() < 32 {
            let child = Command::new("sleep")
                .arg("0.2")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            running.push(child);
        }
    }
    for mut child in running {
        child.wait().unwrap();
    }
}

/// Runs `round` over and over for a few seconds while programs start:
/// the first round that finds what it closed still open ends the test.
fn while_programs_start(mut round: impl FnMut(usize) -> Result<(), String>) {
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| start_programs(&stop));
        let until = Instant::now() + Duration::from_secs(5);
        let mut found = Ok(());
        let mut rounds = 0;
        while found.is_ok() && Instant::now() < until {
            found = round(rounds);
            rounds += 1;
        }
        stop.store(true, Relaxed);
        if let Err(found) = found {
            panic!("round {rounds}: {found}");
        }
    });
}

#[test]
fn a_socket_closed_while_programs_start_takes_no_connection() {
    let dir = crate::temp::tempdir().unwrap();
    while_programs_start(|round| {
        let sock = dir.path().join(format!("s{}", round % 64));
        let _ = std::fs::remove_file(&sock);
        drop(UnixListener::bind(&sock).unwrap());
        match connect_at_once(&sock) {
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => Ok(()),
            reached => Err(format!("a closed socket answered: {reached:?}")),
        }
    });
}

#[test]
fn a_connection_closed_while_programs_start_is_closed_for_its_peer() {
    let dir = crate::temp::tempdir().unwrap();
    let listener = UnixListener::bind(dir.path().join("s")).unwrap();
    while_programs_start(|_| {
        let client = UnixStream::connect(dir.path().join("s")).unwrap();
        drop(listener.accept().unwrap().0);
        match peer_closed(&client) {
            true => Ok(()),
            false => Err("a closed connection is open for its peer".to_owned()),
        }
    });
}
