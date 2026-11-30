//! What this crate makes of a directory of Windows that is reached over
//! the network.
//!
//! The one who runs the tests names a directory on a share that may be
//! written to in `ALT_OS_TEST_SHARE`; without it the tests here are
//! reported as not run.

use alt_os::{fs, holes, temp};
use std::path::PathBuf;

const NAMED_IN: &str = "ALT_OS_TEST_SHARE";

/// Why the tests here cannot run, where they cannot.
pub fn unmet() -> Option<&'static str> {
    let named = std::env::var_os(NAMED_IN).is_some();
    (!named).then_some("ALT_OS_TEST_SHARE names no directory on a network share")
}

fn share() -> PathBuf {
    let share = PathBuf::from(std::env::var_os(NAMED_IN).unwrap());
    println!("     on the share {}", share.display());
    share
}

fn a_share_has_no_flush_of_a_directory_and_fails_nothing_for_it() {
    let parent = temp::tempdir_in(share()).unwrap();
    std::fs::write(parent.path().join("made"), b"x").unwrap();
    assert_eq!(
        fs::sync_dir(parent.path()).unwrap(),
        fs::Flushed::Unsupported
    );
    // what is no answer of a file system stays an error
    let error = fs::sync_dir(&parent.path().join("missing")).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

/// A share says where a file has holes as its server sees fit, and
/// calls itself NTFS over any file system: it is not believed.
fn a_file_on_a_share_is_data_all_through_whatever_the_share_tells_of_holes() {
    use std::os::windows::fs::FileExt;
    let parent = temp::tempdir_in(share()).unwrap();
    let mut open = std::fs::File::options();
    let file = open.read(true).write(true).create_new(true);
    let file = file.open(parent.path().join("holed")).unwrap();
    holes::allow(&file).unwrap();
    assert_eq!(file.seek_write(&[7; 10_000], 0).unwrap(), 10_000);
    let length = (64 << 20) + 10_000;
    file.set_len(length).unwrap();
    assert_eq!(holes::data_from(&file, 0).unwrap(), Some((0, length)));
    let within = 32 << 20;
    assert_eq!(
        holes::data_from(&file, within).unwrap(),
        Some((within, length))
    );
}

tests![
    a_share_has_no_flush_of_a_directory_and_fails_nothing_for_it,
    a_file_on_a_share_is_data_all_through_whatever_the_share_tells_of_holes,
];
