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
    let mut waits = 500;
    while waits > 0 && alt_os::sys::kill(killed, 0).is_ok() {
        std::thread::sleep(std::time::Duration::from_millis(10));
        waits -= 1;
    }
    assert!(root.join(".alt/daemon.sock").exists());
    let said = output(root, &["status"], true);
    let _stop = Stop(daemon_pid(root), false);
    assert!(said.status.success(), "{said:?}");
    let log = root.join(".alt/daemon.log");
    let told = format!(
        "warning: the daemon of this repository ended without being asked to; \
         what it said of it is in {}\n",
        log.display()
    );
    assert_eq!(String::from_utf8_lossy(&said.stderr), told);
}
