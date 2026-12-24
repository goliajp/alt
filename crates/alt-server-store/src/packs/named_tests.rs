use super::{pack_directory_at, pack_directory_named, segment_file};

#[test]
fn the_directory_of_a_repository_is_named_with_nothing_made_for_it() {
    let temp = alt_os::temp::tempdir().unwrap();
    let root = temp.path();
    let named = pack_directory_named(root, "repository");
    assert!(named.starts_with(root.join("packs")));
    assert_ne!(named, pack_directory_named(root, "another"));
    assert!(!root.join("packs").exists(), "naming it made a directory");
    // it is where the directory is made on first use, and where its segments are
    let bytes = crate::ByteStore::open(root).unwrap();
    assert_eq!(pack_directory_at(&bytes, "repository").unwrap(), named);
    assert!(named.is_dir());
    let segment = segment_file(root, "repository", &"a".repeat(32)).unwrap();
    assert_eq!(segment.parent(), Some(named.as_path()));
}
