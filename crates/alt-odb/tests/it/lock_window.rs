//! A lock on the lock file of a store that is taken through a descriptor
//! of its own is let go of by unlocking it. Closed alone, the lock would
//! stay for as long as a child another thread makes at that moment has
//! the descriptor: a reader that asks whether a writer is at it, and a
//! sink that records what it synced, would leave the store locked for a
//! moment with nobody at it.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use alt_git_codec::{HashAlgo, ObjectId, ObjectKind};
use alt_odb::NativeOdb;

fn put(odb: &mut NativeOdb, n: usize) -> ObjectId {
    let data = format!("object {n} beside children\n").into_bytes();
    let oid = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Blob, &data);
    odb.put(oid, ObjectKind::Blob, &data).unwrap();
    odb.flush().unwrap();
    oid
}

/// Whether nothing holds the lock file of the store in `dir`.
fn free(dir: &Path) -> bool {
    let file = std::fs::File::open(dir.join("odb.lock")).unwrap();
    let free = alt_os::lock::try_acquire(&file, alt_os::lock::Mode::Exclusive).unwrap();
    let _ = alt_os::lock::release(&file);
    free
}

/// Has a reader ask whether a writer is at it, or a sink record what it
/// synced, as `ALT_LOCK_WINDOW` names, again and again while other
/// threads make children, and tries the lock after each: free at once.
/// Run by the tests beneath it in a process of its own: the children
/// would hold what the tests beside it have open.
#[test]
#[ignore = "run by the tests beneath it, in a process of its own"]
fn locks_let_go_beside_children_being_made() {
    let Some(which) = std::env::var_os("ALT_LOCK_WINDOW") else {
        return;
    };
    let tmp = alt_os::temp::tempdir().unwrap();
    let dir = tmp.path();
    let mut writer = NativeOdb::open(dir).unwrap();
    put(&mut writer, 0);
    writer.set_defer_durability(true);
    let sink = writer.sink().unwrap();
    let mut reader = NativeOdb::reading(dir);
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    alt_os::process::Command::new("true").status().unwrap();
                }
            });
        }
        let mut once = |n: usize| {
            let oid = put(&mut writer, n);
            if which == "sink" {
                sink.fsync().unwrap();
                return free(dir);
            }
            // the files grew: the reader asks whether a writer is at it
            assert!(reader.contains(&oid).is_ok());
            put(&mut writer, n + 100_000);
            reader.follow_behind_writer().unwrap();
            free(dir)
        };
        // a sink syncs each time, which is slow: it has fewer turns
        let turns = if which == "sink" { 400 } else { 1500 };
        let all = (1..=turns).all(&mut once);
        done.store(true, Ordering::Relaxed);
        assert!(all, "the lock was found held while nobody held it");
    });
}

fn alone(which: &str) {
    let mut alone = alt_os::process::Command::new(std::env::current_exe().unwrap());
    let named = "lock_window::locks_let_go_beside_children_being_made";
    alone.args(["--ignored", "--exact", named]);
    let out = alone.env("ALT_LOCK_WINDOW", which).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
}

#[test]
fn the_lock_a_reader_asks_with_is_free_at_once_while_children_are_being_made() {
    alone("reader");
}

#[test]
fn the_lock_a_sink_records_under_is_free_at_once_while_children_are_being_made() {
    alone("sink");
}
