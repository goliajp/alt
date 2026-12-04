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
