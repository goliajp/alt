//! The record of a working tree is written under a lock, which a process
//! that is stopped may hold for long. A scan does not wait for it: the
//! record is a cache, and what is not kept now the next scan learns
//! again. `status --no-stat` is run to have the record put right: it
//! waits a while, and where it cannot write the record it prints what
//! it read all the same, ends as `status` ends, and says in one line
//! why the record is as it was.

use std::os::unix::fs::FileExt;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::scan_daemon::run;
use crate::status_no_stat::hidden_change;
use crate::written_unstaged::listed;

const PLAIN: [&str; 2] = ["status", "--json"];
const REREAD: [&str; 3] = ["status", "--no-stat", "--json"];

/// What a command that ended well listed as changed and not staged, and
/// what it said beside its answer.
fn unstaged(ended: std::process::Output) -> (Vec<String>, String) {
    assert!(ended.status.success(), "{ended:?}");
    let json = String::from_utf8(ended.stdout).unwrap();
    (
        listed(&json, "unstaged"),
        String::from_utf8(ended.stderr).unwrap(),
    )
}

/// The lock on the record of a tree, held until this is dropped: let
/// go of by unlocking it. Closed alone, it would stay held for as long
/// as a child that a test beside this one makes at that moment has it
/// open, and the next scan would find the record locked.
pub(crate) struct HeldLock(std::fs::File);

impl Drop for HeldLock {
    fn drop(&mut self) {
        alt_os::sys::flock(&self.0, alt_os::sys::LOCK_UN).unwrap();
    }
}

/// The lock on the record of the tree at `root`, held by this process
/// as a command holds it.
pub(crate) fn held_lock(root: &Path) -> HeldLock {
    let mut lock = std::fs::OpenOptions::new();
    lock.read(true).write(true).create(true).truncate(false);
    let lock = lock.open(root.join(".alt/index.scan.lock")).unwrap();
    let named = format!("{:<15}\n", std::process::id());
    lock.write_all_at(named.as_bytes(), 0).unwrap();
    alt_os::sys::flock(&lock, alt_os::sys::LOCK_EX).unwrap();
    HeldLock(lock)
}

/// What `alt` with `args` printed once it ended by itself. That it
/// ends while a lock is held tells that it does not wait for the lock;
/// how long it takes is the machine's to say, and the bound here ends a
/// run that would never end.
pub(crate) fn ended(root: &Path, args: &[&str]) -> std::process::Output {
    let mut command = crate::alt_command();
    command
        .current_dir(root)
        .env("ALT_NO_DAEMON", "1")
        .args(args)
        .stdout(alt_os::process::Stdio::piped())
        .stderr(alt_os::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    let began = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if began.elapsed() > Duration::from_secs(600) {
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

const NOT_RECORDED: &str = "warning: what was read is not recorded: ";

#[test]
fn reading_again_waits_for_the_lock_then_lists_and_names_who_holds_it() {
    let dir = hidden_change();
    let root = dir.path();
    let lock = held_lock(root);
    let began = Instant::now();
    let reread = ended(root, &["status", "--no-stat"]);
    assert!(began.elapsed() >= Duration::from_secs(1), "it did not wait");
    assert!(reread.status.success());
    let listed = String::from_utf8(reread.stdout).unwrap();
    assert!(listed.contains("modified:   a.txt"), "{listed}");
    let said = String::from_utf8(reread.stderr).unwrap();
    let holder = format!("process {} holds the lock on it\n", std::process::id());
    assert_eq!(said, format!("{NOT_RECORDED}{holder}"));
    // the record is as it was, and hides the change from a scan still
    assert_eq!(unstaged(ended(root, &PLAIN)), (vec![], String::new()));
    drop(lock);
    let changed = vec!["a.txt".to_owned()];
    assert_eq!(
        unstaged(ended(root, &REREAD)),
        (changed.clone(), String::new())
    );
    assert_eq!(unstaged(ended(root, &PLAIN)), (changed, String::new()));
}

#[test]
fn reading_again_lists_where_the_record_cannot_be_written() {
    let dir = hidden_change();
    let root = dir.path();
    // nothing opens a directory to write to it, whoever runs the test
    let lock = root.join(".alt/index.scan.lock");
    let _ = std::fs::remove_file(&lock);
    std::fs::create_dir(&lock).unwrap();
    let reread = ended(root, &["status", "--no-stat"]);
    assert!(reread.status.success());
    let listed = String::from_utf8(reread.stdout).unwrap();
    assert!(listed.contains("modified:   a.txt"), "{listed}");
    let said = String::from_utf8(reread.stderr).unwrap();
    assert!(
        said.starts_with(NOT_RECORDED) && said.lines().count() == 1,
        "{said}"
    );
    // an answer in JSON carries the line, as it does every diagnostic
    let reread = ended(root, &REREAD);
    let json = String::from_utf8_lossy(&reread.stdout).into_owned();
    assert!(
        json.contains("\"diagnostics\":") && json.contains("not recorded"),
        "{json}"
    );
    let changed = vec!["a.txt".to_owned()];
    assert_eq!(unstaged(reread), (changed.clone(), String::new()));
    // a scan is as silent about it as about any record it does not keep
    assert_eq!(unstaged(ended(root, &PLAIN)), (vec![], String::new()));
    std::fs::remove_dir(&lock).unwrap();
    assert_eq!(unstaged(ended(root, &REREAD)), (changed, String::new()));
}
