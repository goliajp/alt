//! The record of a working tree is written under a lock, which a process
//! that is stopped may hold for long. A scan does not wait for it: the
//! record is a cache, and what is not kept now the next scan learns
//! again.

use std::os::unix::fs::FileExt;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::scan_daemon::run;

/// The lock on the record of the tree at `root`, held by this process
/// as a command holds it, until the returned file is dropped.
pub(crate) fn held_lock(root: &Path) -> std::fs::File {
    let mut lock = std::fs::OpenOptions::new();
    lock.read(true).write(true).create(true).truncate(false);
    let lock = lock.open(root.join(".alt/index.scan.lock")).unwrap();
    let named = format!("{:<15}\n", std::process::id());
    lock.write_all_at(named.as_bytes(), 0).unwrap();
    alt_os::sys::flock(&lock, alt_os::sys::LOCK_EX).unwrap();
    lock
}

/// What `alt` with `args` printed, where it ended by itself in time.
pub(crate) fn ended(root: &Path, args: &[&str]) -> std::process::Output {
    let mut command = crate::alt_command();
    command
        .current_dir(root)
        .env("ALT_NO_DAEMON", "1")
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    let began = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if began.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            panic!("{args:?} waits");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.wait_with_output().unwrap()
}

#[test]
#[cfg(debug_assertions)]
fn a_scan_does_not_wait_for_the_lock_on_the_record_and_keeps_nothing() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    crate::scan_version::committed(root);
    run(root, &["status"], false);
    crate::status_no_stat::something_to_learn(root);
    let record = root.join(".alt/index.scan");
    let before = std::fs::read(&record).unwrap();
    let lock = held_lock(root);
    let scanned = ended(root, &["status", "--json"]);
    assert!(scanned.status.success());
    let said = String::from_utf8(scanned.stdout).unwrap();
    assert!(said.contains("\"clean\":true"), "{said}");
    assert_eq!(std::fs::read(&record).unwrap(), before);
    drop(lock);
    // the next scan learns it again, and keeps it
    assert!(ended(root, &["status", "--json"]).status.success());
    assert_ne!(std::fs::read(&record).unwrap(), before);
}
