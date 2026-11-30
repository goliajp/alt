use alt_os::map::Mmap;
use alt_os::{fs, temp};
use std::fs::File;
use std::io::{self, Read};

fn a_file_takes_the_name_of_another_that_lives_on_for_who_has_it_open() {
    let parent = temp::tempdir().unwrap();
    let (from, to) = (parent.path().join("from"), parent.path().join("to"));
    std::fs::write(&from, b"new").unwrap();
    std::fs::write(&to, b"old").unwrap();
    let mut held = File::open(&to).unwrap();
    // SAFETY: nothing writes the file
    let mapped = unsafe { Mmap::map(&held).unwrap() };
    fs::replace(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
    assert!(!from.exists());
    let mut text = String::new();
    held.read_to_string(&mut text).unwrap();
    assert_eq!(text, "old");
    assert_eq!(&mapped[..], b"old");

    // onto a name nothing has
    let fresh = parent.path().join("fresh");
    fs::replace(&to, &fresh).unwrap();
    assert_eq!(std::fs::read(&fresh).unwrap(), b"new");
    // and of what is not there
    let error = fs::replace(&from, &to).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let nowhere = parent.path().join("missing").join("to");
    let error = fs::replace(&fresh, &nowhere).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(std::fs::read(&fresh).unwrap(), b"new");
}

fn a_file_that_others_may_not_write_is_replaced() {
    let parent = temp::tempdir().unwrap();
    let (from, to) = (parent.path().join("from"), parent.path().join("to"));
    std::fs::write(&from, b"new").unwrap();
    std::fs::write(&to, b"old").unwrap();
    let mut permissions = std::fs::metadata(&to).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&to, permissions).unwrap();
    fs::replace(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
}

fn a_directory_is_renamed_as_a_file_is() {
    let parent = temp::tempdir().unwrap();
    let (from, to) = (parent.path().join("from"), parent.path().join("to"));
    std::fs::create_dir(&from).unwrap();
    std::fs::write(from.join("inside"), b"x").unwrap();
    fs::replace(&from, &to).unwrap();
    assert_eq!(std::fs::read(to.join("inside")).unwrap(), b"x");
    let beside = parent.path().join("beside");
    fs::rename_exclusive(&to, &beside).unwrap();
    assert_eq!(std::fs::read(beside.join("inside")).unwrap(), b"x");
    std::fs::create_dir(&to).unwrap();
    let error = fs::rename_exclusive(&beside, &to).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
}

fn an_exclusive_rename_leaves_a_name_that_is_taken() {
    let parent = temp::tempdir().unwrap();
    let (from, to) = (parent.path().join("from"), parent.path().join("to"));
    std::fs::write(&from, b"new").unwrap();
    fs::rename_exclusive(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
    assert!(!from.exists());

    std::fs::write(&from, b"newer").unwrap();
    let error = fs::rename_exclusive(&from, &to).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&to).unwrap(), b"new");
    assert_eq!(std::fs::read(&from).unwrap(), b"newer");
    let missing = parent.path().join("missing");
    let error = fs::rename_exclusive(&missing, &parent.path().join("other")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

fn the_identity_of_a_file_is_one_by_every_name_and_no_other_files() {
    let parent = temp::tempdir().unwrap();
    let (one, other) = (parent.path().join("one"), parent.path().join("other"));
    std::fs::write(&one, b"same").unwrap();
    std::fs::write(&other, b"same").unwrap();
    let first = File::open(&one).unwrap();
    let identity = fs::identity(&first).unwrap();
    assert_eq!(fs::identity(&File::open(&one).unwrap()).unwrap(), identity);
    assert_eq!(fs::identity(&first.try_clone().unwrap()).unwrap(), identity);
    assert_ne!(
        fs::identity(&File::open(&other).unwrap()).unwrap(),
        identity
    );
    // it goes with the file to a new name
    let moved = parent.path().join("moved");
    fs::replace(&one, &moved).unwrap();
    assert_eq!(
        fs::identity(&File::open(&moved).unwrap()).unwrap(),
        identity
    );
    let linked = parent.path().join("linked");
    std::fs::hard_link(&moved, &linked).unwrap();
    assert_eq!(
        fs::identity(&File::open(&linked).unwrap()).unwrap(),
        identity
    );
    // and a file put where it was is another
    std::fs::write(&one, b"same").unwrap();
    assert_ne!(fs::identity(&File::open(&one).unwrap()).unwrap(), identity);
}

fn a_directory_is_flushed_to_the_disk() {
    let parent = temp::tempdir().unwrap();
    std::fs::write(parent.path().join("made"), b"x").unwrap();
    assert_eq!(fs::sync_dir(parent.path()).unwrap(), fs::Flushed::Done);
    let nested = parent.path().join("a").join("b");
    std::fs::create_dir_all(&nested).unwrap();
    assert_eq!(fs::sync_dir(&nested).unwrap(), fs::Flushed::Done);
    let error = fs::sync_dir(&parent.path().join("missing")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let error = fs::sync_dir(&parent.path().join("made").join("under")).unwrap_err();
    assert_ne!(error.kind(), io::ErrorKind::Unsupported);
}

/// The file system of the processes answers `EINVAL`.
#[cfg(target_os = "linux")]
fn a_file_system_with_no_flush_of_a_directory_says_so_and_fails_nothing() {
    let proc = std::path::Path::new("/proc");
    assert_eq!(fs::sync_dir(proc).unwrap(), fs::Flushed::Unsupported);
    let own = std::path::Path::new("/proc/self");
    assert_eq!(fs::sync_dir(own).unwrap(), fs::Flushed::Unsupported);
}

/// The file system of the devices cannot have a drive write out its
/// cache (`ENOTSUP`), and takes the flush that asks for less.
#[cfg(target_os = "macos")]
fn a_file_system_with_no_drive_to_flush_is_asked_for_what_it_has() {
    let devices = std::path::Path::new("/dev");
    assert_eq!(fs::sync_dir(devices).unwrap(), fs::Flushed::Done);
}

fn a_disk_tells_the_room_it_has_left() {
    let parent = temp::tempdir().unwrap();
    let before = fs::available(parent.path()).unwrap();
    assert!(before > 0);
    // within what else is written on the machine meanwhile: the room is
    // that of the disk, not of the directory
    let inside = parent.path().join("inside");
    std::fs::create_dir(&inside).unwrap();
    let within = fs::available(&inside).unwrap();
    assert!(within.abs_diff(before) < 1 << 30, "{before} {within}");
    let error = fs::available(&parent.path().join("missing")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

tests![
    a_file_takes_the_name_of_another_that_lives_on_for_who_has_it_open,
    a_file_that_others_may_not_write_is_replaced,
    a_directory_is_renamed_as_a_file_is,
    an_exclusive_rename_leaves_a_name_that_is_taken,
    the_identity_of_a_file_is_one_by_every_name_and_no_other_files,
    a_directory_is_flushed_to_the_disk,
    #[cfg(target_os = "linux")]
    a_file_system_with_no_flush_of_a_directory_says_so_and_fails_nothing,
    #[cfg(target_os = "macos")]
    a_file_system_with_no_drive_to_flush_is_asked_for_what_it_has,
    a_disk_tells_the_room_it_has_left,
];
