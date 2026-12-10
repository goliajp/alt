//! A daemon that ended without being asked to is told of by the next
//! command, with where it said why.

use crate::scan_daemon::{Stop, daemon_pid, output, run, write};

#[test]
fn a_daemon_that_ended_without_being_asked_to_is_told_of_with_its_log() {
    let held = crate::scene::Scene::new();
    let root = held.path();
    run(root, &["init"], false);
    write(root, "a.txt", "a\n");
    run(root, &["add", "."], false);
    run(root, &["commit", "-m", "base"], false);
    run(root, &["status"], true);
    let killed = daemon_pid(root);
    // as the system ends a process, which leaves its socket behind
    alt_os::sys::kill(killed, alt_os::sys::SIGKILL).unwrap();
    let five = std::time::Duration::from_secs(5);
    assert!(crate::scene::ended_within(killed as u32, five));
    assert!(root.join(".alt/daemon.sock").exists());
    let said = output(root, &["status"], true);
    let _stop = Stop(daemon_pid(root), false);
    assert!(said.status.success(), "{said:?}");
    // the command finds its repository from where it runs, by the path
    // the system gives for it, which on macOS is not the one it was made at
    let log = root.canonicalize().unwrap().join(".alt/daemon.log");
    let told = format!(
        "warning: the daemon of this repository ended without being asked to; \
         what it said of it is in {}\n",
        log.display()
    );
    assert_eq!(String::from_utf8_lossy(&said.stderr), told);
}

/// A daemon a command sent SIGTERM while it was stopped ends once it is
/// continued, and leaves its socket: the next command does not take that
/// for an end it was not asked for. macOS ends it as it is sent the
/// signal, and the command takes away what it left.
#[test]
fn a_daemon_that_ends_later_as_it_was_asked_to_is_not_told_of() {
    let held = crate::scene::Scene::new();
    let root = held.path();
    run(root, &["init"], false);
    write(root, "a.txt", "a\n");
    run(root, &["add", "."], false);
    run(root, &["commit", "-m", "base"], false);
    run(root, &["status"], true);
    let named = daemon_pid(root);
    alt_os::sys::kill(named, alt_os::sys::SIGSTOP).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !alt_os::process::suspended(named as u32) {
        assert!(std::time::Instant::now() < until, "it was never stopped");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let sock = root.join(".alt/daemon.sock");
    let halted = alt_cli::daemon_meta::halt(&sock, named as u32, std::time::Duration::from_secs(5));
    match cfg!(target_os = "macos") {
        true => assert_eq!(halted, alt_cli::daemon_meta::Halted::Stopped),
        false => assert_eq!(halted, alt_cli::daemon_meta::Halted::Suspended),
    }
    // on macOS the SIGTERM has ended it already, stopped as it was
    if cfg!(target_os = "linux") {
        alt_os::sys::kill(named, alt_os::sys::SIGCONT).unwrap();
    }
    let five = std::time::Duration::from_secs(5);
    assert!(crate::scene::ended_within(named as u32, five));
    assert_eq!(sock.exists(), cfg!(target_os = "linux"));
    let said = output(root, &["status"], true);
    let _stop = Stop(daemon_pid(root), false);
    assert!(said.status.success(), "{said:?}");
    assert_eq!(String::from_utf8_lossy(&said.stderr), "");
}
