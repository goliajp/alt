//! A tree on a file system that takes the two forms of a name, its
//! letters put together or taken apart, for one name is not watched: an
//! event names a file in the form it was given, which need not be the
//! form the index has it in.

use alt_worktree::Snapshot;

use crate::delta::{ALGO, fixture, index_of};
use crate::watch::start;

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes the two forms of a name for one"]
fn a_tree_where_the_forms_of_a_name_are_one_name_is_not_watched() {
    let place = std::env::var_os("ALT_CASEFOLD_DIR").expect("ALT_CASEFOLD_DIR names a directory");
    let dir = alt_os::temp::tempdir_in(place).unwrap();
    let root = dir.path();
    std::fs::write(root.join("\u{e4}"), "").unwrap();
    let one = root.join("a\u{308}").exists();
    assert!(
        one,
        "the two forms of a name are two names in {}",
        root.display()
    );
    std::fs::remove_file(root.join("\u{e4}")).unwrap();
    fixture(root);
    let snapshot = Snapshot::of_index(&index_of(root), b"one", ALGO, None);
    std::fs::create_dir(root.join(".alt")).unwrap();
    let refused = start(root, usize::MAX, &snapshot).err().unwrap();
    assert_eq!(refused.kind(), std::io::ErrorKind::Unsupported);
    // nothing is left of the question
    let left: Vec<_> = std::fs::read_dir(root.join(".alt")).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A directory marked to fold case for itself, in a tree whose root
/// tells case apart: an event in it names a file as it is spelled
/// there, which need not be how the index has it.
#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that has each directory fold case for itself"]
fn a_tree_with_a_directory_that_folds_case_for_itself_is_not_watched() {
    let place = std::env::var_os("ALT_CASEFOLD_DIR").expect("ALT_CASEFOLD_DIR names a directory");
    let above = std::path::Path::new(&place).parent().unwrap().to_owned();
    let dir = alt_os::temp::tempdir_in(above).unwrap();
    let root = dir.path();
    fixture(root);
    assert!(!root.join(".GITIGNORE").exists());
    let snapshot = Snapshot::of_index(&index_of(root), b"one", ALGO, None);
    std::fs::create_dir(root.join(".alt")).unwrap();
    // watched while no directory of it folds case
    assert!(start(root, usize::MAX, &snapshot).is_ok());
    let marked = root.join("marked");
    std::fs::create_dir(&marked).unwrap();
    let chattr = alt_os::process::Command::new("chattr")
        .arg("+F")
        .arg(&marked)
        .status();
    assert!(chattr.unwrap().success());
    std::fs::write(marked.join("f"), "").unwrap();
    assert!(marked.join("F").exists());
    let refused = start(root, usize::MAX, &snapshot).err().unwrap();
    assert_eq!(refused.kind(), std::io::ErrorKind::Unsupported);
}

/// A directory marked to fold case once the tree is watched, which it
/// can be while it is empty: the tree is watched no longer once a name
/// comes to be in it.
#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that has each directory fold case for itself"]
fn a_directory_marked_to_fold_case_once_the_tree_is_watched_ends_the_watch() {
    use alt_worktree::{Unanswered, Untracked};

    let place = std::env::var_os("ALT_CASEFOLD_DIR").expect("ALT_CASEFOLD_DIR names a directory");
    let above = std::path::Path::new(&place).parent().unwrap().to_owned();
    let dir = alt_os::temp::tempdir_in(above).unwrap();
    let root = dir.path();
    fixture(root);
    let mut snapshot = Snapshot::of_index(&index_of(root), b"one", ALGO, None);
    std::fs::create_dir(root.join(".alt")).unwrap();
    let mut watched = start(root, usize::MAX, &snapshot).unwrap();
    let scan = |watched: &mut alt_worktree::Watched, snapshot: &mut Snapshot| {
        let opts = crate::watch::options(Untracked::Normal, root);
        watched.scan(root, snapshot, &opts, &[], b"").map(|_| ())
    };
    assert_eq!(scan(&mut watched, &mut snapshot), Ok(()));
    let later = root.join("src/later");
    std::fs::create_dir(&later).unwrap();
    assert_eq!(scan(&mut watched, &mut snapshot), Ok(()));
    let marked = alt_os::process::Command::new("chattr")
        .arg("+F")
        .arg(&later)
        .status();
    assert!(marked.unwrap().success());
    std::fs::write(later.join("f"), "").unwrap();
    assert_eq!(
        scan(&mut watched, &mut snapshot),
        Err(Unanswered::Unwatched)
    );
}
