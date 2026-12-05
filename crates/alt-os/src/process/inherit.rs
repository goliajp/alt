//! A program started while another thread makes descriptors gets none
//! of them: it runs with its three streams and nothing else.
//!
//! On macOS a program is started by one call that closes in it every
//! descriptor not named, so that one closed here is closed at once. On
//! Linux a program is started by `fork`: its process holds a copy of
//! every descriptor of this one until `exec` closes those made closed on
//! `exec`, and the kernel wakes the thread that started it before that
//! (in `begin_new_exec`, `exec_mmap` comes before `do_close_on_exec`).
//! There a closed socket can take a connection for a moment after, and
//! what is checked is what the program holds once it runs.

#[cfg(target_os = "macos")]
use super::Child;
use super::{Command, Stdio};
use crate::socket::connect_at_once;
use std::os::unix::net::UnixListener;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// Calls `make` over and over, in a thread of its own, while `check`
/// runs over and over for a few seconds: the first round of `check` that
/// finds a descriptor where none is to be ends the test.
fn while_made(make: impl Fn() + Sync, mut check: impl FnMut(usize) -> Result<(), String>) {
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(SeqCst) {
                make();
            }
        });
        let until = Instant::now() + Duration::from_secs(5);
        let mut found = Ok(());
        let mut rounds = 0;
        while found.is_ok() && Instant::now() < until {
            found = check(rounds);
            rounds += 1;
        }
        stop.store(true, SeqCst);
        if let Err(found) = found {
            panic!("round {rounds}: {found}");
        }
    });
}

#[test]
fn a_program_started_while_sockets_are_made_holds_none_of_them() {
    let dir = crate::temp::tempdir().unwrap();
    let listener = UnixListener::bind(dir.path().join("s")).unwrap();
    let make = || {
        // a socket of this crate's own, and one of the standard library's
        let connected = connect_at_once(&dir.path().join("s")).unwrap();
        drop(listener.accept().unwrap());
        drop(connected);
        let other = dir.path().join("t");
        let _ = std::fs::remove_file(&other);
        drop(UnixListener::bind(&other).unwrap());
    };
    while_made(make, |_| {
        let listed = Command::new("ls")
            .arg("/dev/fd")
            .stderr(Stdio::null())
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        // the three streams, and the directory `ls` reads
        match listed.split_whitespace().collect::<Vec<_>>()[..] {
            ["0", "1", "2", "3"] => Ok(()),
            ref held => Err(format!("the program held {held:?}")),
        }
    });
}

/// Starts short programs, a few at a time, until `stop` is set.
#[cfg(target_os = "macos")]
fn start_programs(stop: &AtomicBool) {
    let mut running: Vec<Child> = Vec::new();
    while !stop.load(SeqCst) {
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

/// Runs `round` over and over for a few seconds while programs start.
#[cfg(target_os = "macos")]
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
        stop.store(true, SeqCst);
        if let Err(found) = found {
            panic!("round {rounds}: {found}");
        }
    });
}

#[cfg(target_os = "macos")]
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

#[cfg(target_os = "macos")]
#[test]
fn a_connection_closed_while_programs_start_is_closed_for_its_peer() {
    let dir = crate::temp::tempdir().unwrap();
    let listener = UnixListener::bind(dir.path().join("s")).unwrap();
    while_programs_start(|_| {
        let client = std::os::unix::net::UnixStream::connect(dir.path().join("s")).unwrap();
        drop(listener.accept().unwrap().0);
        match crate::socket::peer_closed(&client) {
            true => Ok(()),
            false => Err("a closed connection is open for its peer".to_owned()),
        }
    });
}
