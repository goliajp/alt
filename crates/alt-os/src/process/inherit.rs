//! A program started while another thread makes descriptors gets none
//! of them: it runs with its three streams and nothing else.
//!
//! What is checked is what the program holds once it runs. While it is
//! being started its process holds a copy of every descriptor of this
//! one, on Linux until `exec` closes those made closed on `exec` (the
//! kernel wakes the thread that started it before that: in
//! `begin_new_exec`, `exec_mmap` comes before `do_close_on_exec`), and
//! on macOS as well, where `posix_spawn` closes the ones not named only
//! as the new image starts: a socket closed here can take a connection
//! for that moment, on either system.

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
    // a copy of the listener at a number no program opens of its own:
    // compared with `alone` alone, one that leaks into every program
    // would pass unseen
    #[cfg(target_os = "macos")]
    const F_DUPFD_CLOEXEC: std::ffi::c_int = 67;
    #[cfg(target_os = "linux")]
    const F_DUPFD_CLOEXEC: std::ffi::c_int = 1030;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let high = unsafe { crate::sys::fcntl(listener.as_raw_fd(), F_DUPFD_CLOEXEC, 100) };
    assert!(high >= 100, "{}", std::io::Error::last_os_error());
    let copy = unsafe { OwnedFd::from_raw_fd(high) };
    let high = high.to_string();
    // the three streams and what `ls` opens itself (the directory it
    // reads, and more on some systems), with nothing being made
    let alone = held_by_ls();
    assert!(!alone.contains(&high), "the program held {high}: {alone:?}");
    while_made(make, |_| match held_by_ls() {
        held if held == alone && !held.contains(&high) => Ok(()),
        held => Err(format!("the program held {held:?}, alone {alone:?}")),
    });
    drop(copy);
}

/// The descriptors `ls` lists of its own process.
fn held_by_ls() -> Vec<String> {
    let listed = Command::new("ls")
        .arg("/dev/fd")
        .stderr(Stdio::null())
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout);
    listed.split_whitespace().map(str::to_owned).collect()
}
