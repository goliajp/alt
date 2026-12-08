//! A lock that is let go of is free at once, whatever child another
//! thread is making at that moment. A child has every file its parent
//! has open until it becomes another program: a lock let go of by the
//! close of its file alone stays held for that long, and whoever tries
//! it then is told that another holds it.

use alt_os::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use alt_cli::locked::Lock;

/// Takes the lock on a file and lets go of it, again and again,
/// while other threads make children. Run by the test beneath it in a
/// process of its own: the children would hold for a moment whatever
/// the tests beside it have open.
#[test]
#[ignore = "run by the test beneath it, in a process of its own"]
fn locks_let_go_beside_children_being_made() {
    if std::env::var_os("ALT_LOCK_WINDOW").is_none() {
        return;
    }
    let dir = alt_os::temp::tempdir().unwrap();
    let path = dir.path().join("lock");
    std::fs::write(&path, "").unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    Command::new("true").status().unwrap();
                }
            });
        }
        let free = |_| {
            Lock::try_now(std::fs::File::open(&path).unwrap())
                .unwrap()
                .is_some()
        };
        let all = (0..3000).all(free);
        done.store(true, Ordering::Relaxed);
        assert!(all, "the lock was found held while nobody held it");
    });
}

#[test]
fn a_lock_let_go_is_free_at_once_while_children_are_being_made() {
    let this = std::env::current_exe().unwrap();
    let named = "lock_order::window::locks_let_go_beside_children_being_made";
    let mut alone = Command::new(this);
    alone.args(["--ignored", "--exact", named]);
    let out = alone.env("ALT_LOCK_WINDOW", "1").output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
}
