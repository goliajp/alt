//! What a daemon that a command starts is handed of the caller of the
//! command: nothing but what the command hands it.

use std::io::Read;
use std::os::fd::AsRawFd;

use crate::like_git::{alt, ok};

/// A caller that hands `alt` a pipe to write to and reads it to its end,
/// as a framework of tests reads what a test writes to a descriptor of
/// its own: the pipe ends with the command, though the daemon the
/// command started runs on for a minute.
#[test]
fn the_pipe_a_caller_hands_a_command_ends_with_it_though_its_daemon_runs_on() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let repo = tmp.path().join("r");
    std::fs::create_dir(&repo).unwrap();
    ok(alt(&repo, &["init"]));
    let (mut read, write) = std::io::pipe().unwrap();
    let mut status = crate::alt_command();
    status
        .current_dir(&repo)
        .env("ALT_DAEMON_IDLE_MS", "60000")
        .args(["status", "--porcelain"]);
    status.hand_down(write.as_raw_fd());
    ok(status.output().unwrap());
    drop(write);
    let meta = std::fs::read_to_string(repo.join(".alt/daemon.meta")).unwrap();
    let daemon: u32 = meta.lines().next().unwrap().parse().unwrap();
    assert!(!alt_os::process::ended(daemon));
    // a program another test starts meanwhile holds the end for a moment
    let mut fds = [alt_os::sys::pollfd {
        fd: read.as_raw_fd(),
        events: alt_os::sys::POLLIN,
        revents: 0,
    }];
    // SAFETY: the array is as long as it is said to be
    let ready = unsafe { alt_os::sys::poll(fds.as_mut_ptr(), 1, 10_000) };
    assert_eq!(ready, 1, "the daemon {daemon} holds the pipe");
    assert_eq!(read.read(&mut [0]).unwrap(), 0);
}
