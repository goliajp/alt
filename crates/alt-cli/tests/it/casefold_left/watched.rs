//! A tree whose files may be named otherwise than its events tell, a
//! repository that ignores case among them, is not watched: the daemon
//! says why on `status`, and answers by scanning, as a direct run does.
//! These need `ALT_CASEFOLD_DIR`, a directory on an ext4 file system made
//! with casefold, which takes the two forms of a name, its letters put
//! together or taken apart, for one name as well.

use std::path::Path;

use super::spelt::mark;
use crate::casefold::place;
use crate::scan_daemon::{Stop, agree, daemon_pid, run, watching, write};
use crate::scan_daemon_mounts::{told, unwatched_for};

/// A repository at `root` with one commit of `files`, and its daemon
/// started, which is not to watch the tree.
fn served(root: &Path, files: &[&str]) -> Stop {
    run(root, &["init"], false);
    for file in files {
        write(root, file, &format!("{file}\n"));
    }
    run(root, &["add", "."], false);
    run(root, &["commit", "-m", "base"], false);
    run(root, &["status"], true);
    Stop(daemon_pid(root), false)
}

/// What the daemon says, and that it scans: a change no event was
/// taken for is in its answer as in a direct run's.
fn scanned(root: &Path, stop: &Stop, why: &str, changed: &str) {
    agree(root, "served");
    assert!(!watching(stop.0));
    unwatched_for(&told(root), why);
    write(root, changed, "changed\n");
    let status = agree(root, "changed");
    assert!(
        status.contains(&format!("modified:   {changed}")),
        "{status}"
    );
    assert!(!watching(stop.0));
    unwatched_for(&told(root), why);
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_tree_on_a_file_system_that_folds_names_is_scanned_and_status_says_why() {
    let held = crate::scene::Scene::new_in(&place());
    let root = held.path();
    let stop = served(root, &["a.txt", "d/b.txt"]);
    // made here, the repository ignores case, as git's does
    let why = "the repository ignores case (core.ignoreCase)";
    scanned(root, &stop, why, "d/b.txt");
    run(root, &["config", "core.ignoreCase", "false"], false);
    let why = "watching it failed: the file system takes the two forms of a name, \
               its letters put together or taken apart, for one name";
    scanned(root, &stop, why, "a.txt");
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_tree_with_a_directory_marked_to_fold_case_is_scanned_and_status_says_why() {
    let held = crate::scene::Scene::new_in(&place());
    // the tree takes names as bytes, but for the one directory marked
    let root = held.path().join("plain");
    std::fs::create_dir(&root).unwrap();
    mark(&root, false);
    std::fs::create_dir(root.join("folds")).unwrap();
    mark(&root.join("folds"), true);
    let stop = served(&root, &["a.txt", "folds/b.txt"]);
    let why = "watching it failed: a directory of the tree is marked to fold case";
    scanned(&root, &stop, why, "folds/b.txt");
}
