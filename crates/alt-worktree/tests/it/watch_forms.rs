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
