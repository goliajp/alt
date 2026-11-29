//! What Windows does unlike the other systems, and what this crate makes
//! of it.

use alt_os::dir::{Dir, Kind};
use alt_os::lock::{self, Mode};
use alt_os::map::Mmap;
use alt_os::{fs, holes, path, temp};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// The share mode that lets others read and write a file and not delete
/// it: what a program that does not ask for more opens a file with.
const NOT_DELETED: u32 = 0x3;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const ERROR_USER_MAPPED_FILE: i32 = 1224;
/// Longer than any path without the long path prefix may be.
const MAX_PATH: usize = 260;

fn names(directory: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let each =
        |entry: alt_os::dir::Entry<'_>| names.push(entry.name().to_str().unwrap().to_owned());
    Dir::open(directory).unwrap().each(each).unwrap();
    names.sort();
    names
}

/// A directory whose path is far longer than [`MAX_PATH`].
fn deep(root: &Path) -> PathBuf {
    let deep = root.join("d".repeat(200)).join("e".repeat(200));
    std::fs::create_dir_all(&deep).unwrap();
    assert!(deep.as_os_str().len() > MAX_PATH + 100);
    deep
}

fn a_path_longer_than_the_old_limit_is_one_like_any_other() {
    let root = temp::tempdir().unwrap();
    let deep = deep(root.path());
    let mut file = temp::NamedTempFile::new_in(&deep).unwrap();
    file.write_all(b"deep").unwrap();
    let reopened = file.reopen().unwrap();
    assert_eq!(
        fs::identity(&reopened).unwrap(),
        fs::identity(file.as_file()).unwrap()
    );
    let target = deep.join("f".repeat(200));
    file.persist(&target).unwrap();
    let beside = deep.join("g".repeat(200));
    std::fs::write(&beside, b"old").unwrap();
    fs::replace(&target, &beside).unwrap();
    let error = fs::rename_exclusive(&beside, &deep).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    fs::rename_exclusive(&beside, &target).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"deep");
    fs::sync_dir(&deep).unwrap();
    assert!(fs::available(&deep).unwrap() > 0);

    let mut private = temp::Builder::new();
    let private = private.owner_only().tempdir_in(&deep).unwrap();
    temp::emptied(&deep.join("emptied")).unwrap();
    drop(temp::tempfile_in(&deep).unwrap());
    let private = private
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let mut expected = ["emptied".to_owned(), "f".repeat(200), private];
    expected.sort();
    assert_eq!(names(&deep), expected);

    // and relative to the directory the process is in
    let relative = temp::tempdir_in(".").unwrap();
    let name = relative.path().file_name().unwrap().to_owned();
    assert!(Dir::open(Path::new(&name)).is_ok());
}

fn a_name_that_is_a_devices_is_no_file_and_one_that_ends_in_a_dot_loses_it() {
    let root = temp::tempdir().unwrap();
    let from = root.path().join("from");
    std::fs::write(&from, b"kept").unwrap();
    // `NUL` in any directory is the device that takes everything written
    for call in [fs::replace, fs::rename_exclusive] {
        assert!(call(&from, &root.path().join("NUL")).is_err());
        assert_eq!(std::fs::read(&from).unwrap(), b"kept");
    }
    assert_eq!(names(root.path()), ["from"]);
    // as to every program of Windows, the name `to. ` is the name `to`
    fs::rename_exclusive(&from, &root.path().join("to. ")).unwrap();
    assert_eq!(names(root.path()), ["to"]);
    std::fs::write(&from, b"other").unwrap();
    let error = fs::rename_exclusive(&from, &root.path().join("to.")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
}

fn a_file_another_program_does_not_let_go_of_is_not_replaced() {
    let root = temp::tempdir().unwrap();
    let (from, to) = (root.path().join("from"), root.path().join("to"));
    std::fs::write(&from, b"new").unwrap();
    std::fs::write(&to, b"old").unwrap();
    let mut open = OpenOptions::new();
    let held = open.read(true).share_mode(NOT_DELETED).open(&to).unwrap();
    let error = fs::replace(&from, &to).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_SHARING_VIOLATION));
    assert_eq!(std::fs::read(&to).unwrap(), b"old");
    assert_eq!(std::fs::read(&from).unwrap(), b"new");
    // nor is the file itself renamed while it is held so
    let error = fs::rename_exclusive(&to, &root.path().join("other")).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_SHARING_VIOLATION));
    drop(held);
    fs::replace(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
}

fn a_lock_covers_no_byte_of_the_file() {
    let mut file = temp::NamedTempFile::new().unwrap();
    file.write_all(b"held").unwrap();
    let holder = file.reopen().unwrap();
    lock::acquire(&holder, Mode::Exclusive).unwrap();
    let other = file.reopen().unwrap();
    let mut byte = [0u8; 1];
    assert_eq!(other.seek_read(&mut byte, 0).unwrap(), 1);
    assert_eq!(other.seek_write(b"H", 0).unwrap(), 1);
    // the lock of the standard library covers every byte a file can
    // have, the one locked here among them: the two keep each other out
    let whole = file.reopen().unwrap();
    assert!(matches!(
        whole.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    lock::release(&holder).unwrap();
    whole.lock().unwrap();
    assert!(!lock::try_acquire(&holder, Mode::Shared).unwrap());
    // and a lock of Windows keeps the others from the bytes it covers
    let error = other.seek_read(&mut byte, 0).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_LOCK_VIOLATION));
    let error = other.seek_write(b"h", 0).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_LOCK_VIOLATION));
    whole.unlock().unwrap();
    assert_eq!(other.seek_read(&mut byte, 0).unwrap(), 1);
    assert_eq!(&byte, b"H");
}

fn a_directory_is_not_locked() {
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const ERROR_INVALID_PARAMETER: i32 = 87;
    let root = temp::tempdir().unwrap();
    let mut open = OpenOptions::new();
    open.read(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    let directory = open.open(root.path()).unwrap();
    for mode in [Mode::Shared, Mode::Exclusive] {
        let error = lock::try_acquire(&directory, mode).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(ERROR_INVALID_PARAMETER));
    }
    lock::release(&directory).unwrap_err();
}

fn a_mapped_file_is_replaced_and_removed_and_not_made_shorter() {
    let root = temp::tempdir().unwrap();
    let (from, to) = (root.path().join("from"), root.path().join("to"));
    std::fs::write(&from, b"new").unwrap();
    std::fs::write(&to, b"old and mapped").unwrap();
    let file = OpenOptions::new().read(true).write(true).open(&to).unwrap();
    // SAFETY: what is done to the file below is what is looked at
    let mapped = unsafe { Mmap::map(&file).unwrap() };
    let error = file.set_len(3).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_USER_MAPPED_FILE));
    file.set_len(100).unwrap();
    assert_eq!(&mapped[..], b"old and mapped");
    fs::replace(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
    assert_eq!(&mapped[..], b"old and mapped");
    drop(file);
    let again = File::open(&to).unwrap();
    // SAFETY: nothing writes the file
    let mapped_again = unsafe { Mmap::map(&again).unwrap() };
    drop(again);
    std::fs::remove_file(&to).unwrap();
    assert!(!to.exists());
    assert_eq!(&mapped_again[..], b"new");
    assert_eq!(names(root.path()), [""; 0]);
}

fn a_name_with_half_a_pair_of_surrogates_is_listed_and_has_no_bytes() {
    let root = temp::tempdir().unwrap();
    let lone = OsString::from_wide(&[0x61, 0xD800, 0x62]);
    std::fs::write(root.path().join(&lone), b"x").unwrap();
    std::fs::write(root.path().join("\u{540d}"), b"y").unwrap();
    let mut found = Vec::new();
    let each = |entry: alt_os::dir::Entry<'_>| {
        found.push((
            path::bytes(entry.name().as_ref()).map(<[u8]>::to_vec),
            entry.kind(),
        ));
        assert!(entry.name() == lone || entry.name() == "\u{540d}");
    };
    Dir::open(root.path()).unwrap().each(each).unwrap();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let named = "\u{540d}".as_bytes().to_vec();
    assert_eq!(found, [(None, Kind::File), (Some(named), Kind::File)]);
    // such a file is renamed and replaced like any other
    fs::replace(&root.path().join(&lone), &root.path().join("plain")).unwrap();
    assert_eq!(std::fs::read(root.path().join("plain")).unwrap(), b"x");
}

fn only_a_file_that_was_marked_has_holes() {
    const MIB: u64 = 1 << 20;
    let plain = temp::tempfile().unwrap();
    plain.seek_write(&[7; 10_000], 0).unwrap();
    plain.set_len(64 * MIB).unwrap();
    assert_eq!(holes::data_from(&plain, 0).unwrap(), Some((0, 64 * MIB)));
    assert_eq!(
        holes::data_from(&plain, 32 * MIB).unwrap(),
        Some((32 * MIB, 64 * MIB))
    );
    let mut read = Vec::new();
    (&plain).take(20_000).read_to_end(&mut read).unwrap();
    assert!(read[10_000..].iter().all(|byte| *byte == 0));
}

/// On whatever file system the temporary files are: what was written is
/// data before it is flushed, also to the first block of a file that may
/// have holes, which ReFS does not tell of until then.
fn what_is_just_written_is_data_before_it_is_flushed() {
    for length in [100, 4096, 10_000, 70_000] {
        let marked = temp::tempfile().unwrap();
        holes::allow(&marked).unwrap();
        marked.seek_write(&vec![7; length], 0).unwrap();
        let length = length as u64;
        assert_eq!(holes::data_from(&marked, 0).unwrap(), Some((0, length)));
        marked.sync_data().unwrap();
        assert_eq!(holes::data_from(&marked, 0).unwrap(), Some((0, length)));
    }
}

/// To the system `sub::$INDEX_ALLOCATION` and `sub:$I30:$INDEX_ALLOCATION`
/// are the directory `sub`.
fn a_name_with_a_colon_is_no_name_of_a_directory_under_one() {
    let root = temp::tempdir().unwrap();
    std::fs::create_dir(root.path().join("sub")).unwrap();
    let directory = Dir::open(root.path()).unwrap();
    assert!(directory.open_child("sub".as_ref()).unwrap().is_some());
    for name in [
        "sub::$INDEX_ALLOCATION",
        "sub:$I30:$INDEX_ALLOCATION",
        "sub:",
        ":sub",
        "C:",
        "sub:stream",
    ] {
        let error = directory.open_child(name.as_ref()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name}");
    }
}

tests![
    a_name_with_a_colon_is_no_name_of_a_directory_under_one,
    a_path_longer_than_the_old_limit_is_one_like_any_other,
    a_name_that_is_a_devices_is_no_file_and_one_that_ends_in_a_dot_loses_it,
    a_file_another_program_does_not_let_go_of_is_not_replaced,
    a_lock_covers_no_byte_of_the_file,
    a_directory_is_not_locked,
    a_mapped_file_is_replaced_and_removed_and_not_made_shorter,
    a_name_with_half_a_pair_of_surrogates_is_listed_and_has_no_bytes,
    only_a_file_that_was_marked_has_holes,
    what_is_just_written_is_data_before_it_is_flushed,
];
