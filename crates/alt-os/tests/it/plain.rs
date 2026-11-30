//! What this crate makes of a file system of Windows that numbers no
//! files and renames none over a file that is open: FAT and exFAT.
//!
//! The one who runs the tests names the root of a volume of such a file
//! system in `ALT_OS_TEST_PLAIN_VOLUME`; without it the tests here are
//! reported as not run.

use alt_os::dir::{Dir, Kind};
use alt_os::{fs, temp};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::path::PathBuf;

const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_INVALID_PARAMETER: i32 = 87;

const NAMED_IN: &str = "ALT_OS_TEST_PLAIN_VOLUME";

/// Why the tests here cannot run, where they cannot.
pub fn unmet() -> Option<&'static str> {
    let named = std::env::var_os(NAMED_IN).is_some();
    (!named).then_some("ALT_OS_TEST_PLAIN_VOLUME names no volume of FAT or exFAT")
}

fn volume() -> PathBuf {
    let volume = PathBuf::from(std::env::var_os(NAMED_IN).unwrap());
    println!("     on the volume {}", volume.display());
    volume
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
    let volume = volume();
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
    let volume = volume();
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

fn set_read_only(path: &std::path::Path) {
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions).unwrap();
}

fn a_file_is_replaced_where_no_open_file_can_be() {
    let volume = volume();
    let parent = temp::tempdir_in(&volume).unwrap();
    let (from, to) = (parent.path().join("from"), parent.path().join("to"));
    std::fs::write(&from, b"new").unwrap();
    std::fs::write(&to, b"old").unwrap();
    fs::replace(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
    assert!(!from.exists());

    // a file that may not be written is replaced as on any file system,
    // and what replaces it is as it was made
    std::fs::write(&from, b"newer").unwrap();
    set_read_only(&to);
    fs::replace(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"newer");
    assert!(!std::fs::metadata(&to).unwrap().permissions().readonly());

    // while a handle has the file open it is not replaced and stays as
    // it is, read-only too
    std::fs::write(&from, b"newest").unwrap();
    set_read_only(&to);
    let held = File::open(&to).unwrap();
    let error = fs::replace(&from, &to).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_ACCESS_DENIED));
    assert_eq!(std::fs::read(&to).unwrap(), b"newer");
    assert_eq!(std::fs::read(&from).unwrap(), b"newest");
    assert!(std::fs::metadata(&to).unwrap().permissions().readonly());
    drop(held);
    fs::replace(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"newest");

    // onto a name nothing has, and of what is not there
    fs::replace(&to, &from).unwrap();
    assert_eq!(std::fs::read(&from).unwrap(), b"newest");
    let error = fs::replace(&to, &from).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

fn an_exclusive_rename_leaves_a_name_that_is_taken() {
    let volume = volume();
    let parent = temp::tempdir_in(&volume).unwrap();
    let (from, to) = (parent.path().join("from"), parent.path().join("to"));
    std::fs::write(&from, b"new").unwrap();
    fs::rename_exclusive(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
    std::fs::write(&from, b"newer").unwrap();
    let error = fs::rename_exclusive(&from, &to).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
    assert_eq!(std::fs::read(&from).unwrap(), b"newer");
}

fn a_file_has_no_identity_where_files_have_no_numbers() {
    let volume = volume();
    let file = temp::NamedTempFile::new_in(&volume).unwrap();
    let error = fs::identity(file.as_file()).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_INVALID_PARAMETER));
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    let error = file.reopen().unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_INVALID_PARAMETER));
    // and a listing, which holds a number made of where each entry lies,
    // tells none: under the root and in a directory below it
    let parent = temp::tempdir_in(&volume).unwrap();
    std::fs::write(parent.path().join("file"), b"12345").unwrap();
    for directory in [&volume, &parent.path().to_path_buf()] {
        let mut told = Vec::new();
        let each = |entry: alt_os::dir::Entry<'_>| told.push(entry.stat().unwrap());
        Dir::open(directory).unwrap().each(each).unwrap();
        assert!(!told.is_empty());
        for stat in &told {
            assert_eq!(stat.file, None);
        }
    }
    let mut size = None;
    let each = |entry: alt_os::dir::Entry<'_>| size = Some(entry.stat().unwrap().size);
    Dir::open(parent.path()).unwrap().each(each).unwrap();
    assert_eq!(size, Some(5));
}

tests![
    the_root_of_a_volume_is_listed_as_the_system_lists_it,
    a_directory_is_walked_from_the_root_of_the_volume_down,
    a_file_is_replaced_where_no_open_file_can_be,
    an_exclusive_rename_leaves_a_name_that_is_taken,
    a_file_has_no_identity_where_files_have_no_numbers,
];
