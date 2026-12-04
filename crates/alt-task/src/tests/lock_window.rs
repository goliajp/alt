//! The lock of a store is let go of by unlocking it when the store is
//! dropped. Closed alone, it would stay for as long as a child another
//! thread makes at that moment has the descriptor.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::Store;

/// Opens and drops a store again and again while other threads make
/// children, and tries its lock after each: free at once. Run by the
/// test beneath it in a process of its own: the children would hold
/// what the tests beside it have open.
#[test]
#[ignore = "run by the test beneath it, in a process of its own"]
fn locks_let_go_beside_children_being_made() {
    if std::env::var_os("ALT_LOCK_WINDOW").is_none() {
        return;
    }
    let dir = alt_os::temp::tempdir().unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    alt_os::process::Command::new("true").status().unwrap();
                }
            });
        }
        let free = |_| {
            drop(Store::open(dir.path()).unwrap());
            let file = std::fs::File::open(dir.path().join("lock")).unwrap();
            let free = alt_os::lock::try_acquire(&file, alt_os::lock::Mode::Exclusive).unwrap();
            let _ = alt_os::lock::release(&file);
            free
        };
        let all = (1..=1500).all(free);
        done.store(true, Ordering::Relaxed);
        assert!(all, "the lock was found held while nobody held it");
    });
}

#[test]
fn the_lock_of_a_store_is_free_at_once_while_children_are_being_made() {
    let mut alone = alt_os::process::Command::new(std::env::current_exe().unwrap());
    let named = "tests::lock_window::locks_let_go_beside_children_being_made";
    alone.args(["--ignored", "--exact", named]);
    let out = alone.env("ALT_LOCK_WINDOW", "1").output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
}
