//! Reparse points of Windows: the ones that stand for another name are
//! links, and every other is the directory or the file it is.

use alt_os::dir::{Dir, Kind};
use alt_os::temp;
use core::ffi::c_void;
use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;

/// A tag of no product, which no driver answers for.
const PLAIN: u32 = 0x0000_2A2A;
/// The same with the bit that lets a directory have entries.
const WITH_ENTRIES: u32 = 0x1000_2A2A;
/// The same with the bit that says it stands for another name.
const STAND_IN: u32 = 0x2000_2A2A;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(
        device: *mut c_void,
        code: u32,
        input: *const c_void,
        input_size: u32,
        output: *mut c_void,
        output_size: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
}

/// Makes what is at `path` a reparse point of `tag`.
fn mark(path: &Path, tag: u32) {
    let mut open = OpenOptions::new();
    open.write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    let file = open.open(path).unwrap();
    // REPARSE_GUID_DATA_BUFFER: the tag, the length of the data, two
    // bytes reserved, the identifier of whose tag it is, the data
    let mut block = [0u8; 28];
    block[..4].copy_from_slice(&tag.to_le_bytes());
    block[4..6].copy_from_slice(&4u16.to_le_bytes());
    block[8..24].copy_from_slice(b"alt-os test tag.");
    let mut returned = 0;
    // SAFETY: the handle is open, the block is as long as is said and
    // nothing is written but the count
    let set = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            block.as_ptr().cast(),
            block.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(set, 0, "{:?}", std::io::Error::last_os_error());
}

fn listed(directory: &Dir) -> Vec<(OsString, Kind)> {
    let mut entries = Vec::new();
    let each =
        |entry: alt_os::dir::Entry<'_>| entries.push((entry.name().to_owned(), entry.kind()));
    directory.each(each).unwrap();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn names(directory: &Dir) -> Vec<OsString> {
    listed(directory).into_iter().map(|entry| entry.0).collect()
}

fn only_what_stands_for_another_name_is_a_link() {
    let root = temp::tempdir().unwrap();
    let at = |name: &str| root.path().join(name);
    std::fs::create_dir_all(at("target").join("inner-dir")).unwrap();
    std::fs::write(at("target").join("inner-file"), b"x").unwrap();
    std::fs::write(at("file"), b"x").unwrap();

    crate::dir::link_to_directory(&at("target"), &at("junction"));
    let mut expected = vec![
        ("file", Kind::File),
        ("junction", Kind::Link),
        ("target", Kind::Dir),
    ];
    // symbolic links are for the accounts that hold the privilege
    match std::os::windows::fs::symlink_dir(at("target"), at("symlink-dir")) {
        Ok(()) => {
            std::os::windows::fs::symlink_file(at("file"), at("symlink-file")).unwrap();
            expected.extend([("symlink-dir", Kind::Link), ("symlink-file", Kind::Link)]);
        }
        Err(error) if error.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD) => {
            println!("     no symbolic link was made: the privilege is not held");
        }
        Err(error) => panic!("{error:?}"),
    }

    // a directory that had entries when it was marked
    std::fs::create_dir_all(at("marked").join("inner-dir")).unwrap();
    std::fs::write(at("marked").join("inner-file"), b"x").unwrap();
    mark(&at("marked"), WITH_ENTRIES);
    // one nothing reaches by its path, since no driver answers for the tag
    std::fs::create_dir(at("marked-bare")).unwrap();
    mark(&at("marked-bare"), PLAIN);
    assert!(std::fs::read_dir(at("marked-bare")).is_err());
    std::fs::create_dir(at("marked-stand-in")).unwrap();
    mark(&at("marked-stand-in"), STAND_IN);
    std::fs::write(at("marked-file"), b"x").unwrap();
    mark(&at("marked-file"), PLAIN);
    expected.extend([
        ("marked", Kind::Dir),
        ("marked-bare", Kind::Dir),
        ("marked-file", Kind::File),
        ("marked-stand-in", Kind::Link),
    ]);
    expected.sort_by_key(|entry| entry.0);

    let directory = Dir::open(root.path()).unwrap();
    let found = listed(&directory);
    let expected: Vec<_> = expected
        .into_iter()
        .map(|(name, kind)| (OsString::from(name), kind))
        .collect();
    assert_eq!(found, expected);

    // what is listed as a directory is opened and walked, and nothing else
    let inner = [OsString::from("inner-dir"), OsString::from("inner-file")];
    for (name, kind) in &found {
        let child = directory.open_child(name).unwrap();
        assert_eq!(child.is_some(), *kind == Kind::Dir, "{name:?}");
        let Some(child) = child else { continue };
        if name == OsStr::new("marked-bare") {
            assert_eq!(names(&child), [""; 0]);
        } else {
            assert_eq!(names(&child), inner, "{name:?}");
            assert!(child.open_child(OsStr::new("inner-dir")).unwrap().is_some());
        }
    }
    // by its path a marked directory with entries is one like another
    assert_eq!(names(&Dir::open(&at("marked")).unwrap()), inner);
    root.close().unwrap();
}

tests![only_what_stands_for_another_name_is_a_link];
