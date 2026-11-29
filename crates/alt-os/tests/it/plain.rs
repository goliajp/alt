//! What this crate makes of a file system of Windows that numbers no
//! files and renames none over a file that is open: FAT and exFAT.
//!
//! The one who runs the tests names the root of a volume of such a file
//! system in `ALT_OS_TEST_PLAIN_VOLUME`; without it the tests here say so
//! and test nothing.

use alt_os::dir::{Dir, Kind};
use alt_os::temp;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

fn volume() -> Option<PathBuf> {
    let named = std::env::var_os("ALT_OS_TEST_PLAIN_VOLUME").map(PathBuf::from);
    match &named {
        Some(volume) => println!("     on the volume {}", volume.display()),
        None => println!("     not run: ALT_OS_TEST_PLAIN_VOLUME names no volume"),
    }
    named
}

fn listed(directory: &Dir) -> Vec<(OsString, Kind)> {
    let mut entries = Vec::new();
    let each =
        |entry: alt_os::dir::Entry<'_>| entries.push((entry.name().to_owned(), entry.kind()));
    directory.each(each).unwrap();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

/// To be the first test here to run: the others make directories in the
/// root.
fn the_root_of_a_volume_is_listed_as_the_system_lists_it() {
    let Some(volume) = volume() else { return };
    let mut expected: Vec<OsString> = std::fs::read_dir(&volume)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    expected.sort();
    // a root with nothing in it has not even the two names of itself and
    // of what is above it, and is the one directory listed as nothing
    println!("     the root holds {} entries", expected.len());
    let found: Vec<OsString> = listed(&Dir::open(&volume).unwrap())
        .into_iter()
        .map(|entry| entry.0)
        .collect();
    assert_eq!(found, expected);
}

fn a_directory_is_walked_from_the_root_of_the_volume_down() {
    let Some(volume) = volume() else { return };
    let parent = temp::tempdir_in(&volume).unwrap();
    std::fs::create_dir_all(parent.path().join("sub").join("deeper")).unwrap();
    std::fs::write(parent.path().join("sub").join("file"), b"x").unwrap();

    let root = Dir::open(&volume).unwrap();
    let name = parent.path().file_name().unwrap();
    assert!(listed(&root).contains(&(name.to_owned(), Kind::Dir)));
    let sub = root.open_child(name).unwrap().unwrap();
    assert_eq!(listed(&sub), [(OsString::from("sub"), Kind::Dir)]);
    let sub = sub.open_child(OsStr::new("sub")).unwrap().unwrap();
    let expected = [("deeper", Kind::Dir), ("file", Kind::File)];
    assert_eq!(
        listed(&sub),
        expected.map(|(name, kind)| (OsString::from(name), kind))
    );
    assert!(sub.open_child(OsStr::new("file")).unwrap().is_none());
    let by_path = Dir::open(&parent.path().join("sub")).unwrap();
    assert_eq!(listed(&by_path).len(), 2);
}

tests![
    the_root_of_a_volume_is_listed_as_the_system_lists_it,
    a_directory_is_walked_from_the_root_of_the_volume_down,
];
