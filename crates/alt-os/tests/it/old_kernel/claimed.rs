//! What a rename on an old kernel that was cut short leaves at the name,
//! and which of it the next rename to that name clears.

use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use alt_os::fs;

use super::{as_on_linux_3_2, held, source};

/// Writes beside `root/target` the claim a rename that was interrupted
/// leaves, which notes that it takes the name as `kind` does, renaming
/// `from`, and, where `made` is given, that the name was taken by it;
/// cut short, without its last NUL, where `whole` is false.
fn claim(root: &Path, kind: &str, from: &Path, made: Option<&Path>, whole: bool) {
    let mut fields: Vec<Vec<u8>> = vec![
        b"alt-claim 1".to_vec(),
        kind.as_bytes().to_vec(),
        b"target".to_vec(),
        from.as_os_str().as_bytes().to_vec(),
    ];
    if let Some(made) = made {
        let found = std::fs::symlink_metadata(made).unwrap();
        fields.push(found.dev().to_string().into_bytes());
        fields.push(found.ino().to_string().into_bytes());
    }
    let mut note: Vec<u8> = fields
        .iter()
        .flat_map(|f| [&f[..], &b"\0"[..]])
        .flatten()
        .copied()
        .collect();
    if !whole {
        note.pop();
    }
    std::fs::write(root.join(".target.alt-claim"), note).unwrap();
}

/// A placeholder as a rename makes one: an empty directory or file with
/// no permission bits; `fill`, where given, is put in first.
fn placeholder(at: &Path, directory: bool, fill: Option<&[u8]>) {
    if directory {
        std::fs::create_dir(at).unwrap();
        if let Some(fill) = fill {
            std::fs::write(at.join("kept"), fill).unwrap();
        }
    } else {
        std::fs::write(at, fill.unwrap_or(b"")).unwrap();
    }
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o0)).unwrap();
}

/// Gives what is at `at` back the permissions a test needs to read it and
/// its temporary directory to be removed.
fn opened(at: &Path) {
    if let Ok(found) = std::fs::symlink_metadata(at) {
        let mode = if found.is_dir() { 0o700 } else { 0o600 };
        std::fs::set_permissions(at, std::fs::Permissions::from_mode(mode)).unwrap();
    }
}

/// Renames `root/new`, made by `source`, to `root/target` as on Linux 3.2.
fn renamed_to_target(root: &Path, directory: bool) -> Result<(), ErrorKind> {
    let (from, to) = (root.join("new"), root.join("target"));
    source(&from, directory, 7);
    as_on_linux_3_2(move || fs::rename_exclusive(&from, &to).map_err(|e| e.kind()))
}

/// What is laid out in a directory before a rename into it.
type Scene = fn(&Path);

/// What a rename that was interrupted after it took the name left is
/// cleared by the next rename to that name, its source still in place: a
/// placeholder directory or file, noted with its inode or cut off before
/// that, or a hard link whose source keeps its own name.
fn what_an_interrupted_rename_left_is_cleared_by_the_next() {
    let scenes: [(&str, Scene); 5] = [
        ("dir", |root| {
            placeholder(&root.join("target"), true, None);
            claim(
                root,
                "dir",
                &root.join("old"),
                Some(&root.join("target")),
                true,
            );
        }),
        ("dir", |root| {
            placeholder(&root.join("target"), true, None);
            claim(root, "dir", &root.join("old"), None, true);
        }),
        ("file", |root| {
            placeholder(&root.join("target"), false, None);
            claim(
                root,
                "file",
                &root.join("old"),
                Some(&root.join("target")),
                true,
            );
        }),
        ("file", |root| {
            placeholder(&root.join("target"), false, None);
            claim(
                root,
                "file",
                &root.join("old"),
                Some(&root.join("target")),
                false,
            );
        }),
        ("link", |root| {
            std::fs::hard_link(root.join("old"), root.join("target")).unwrap();
            claim(
                root,
                "link",
                &root.join("old"),
                Some(&root.join("old")),
                true,
            );
        }),
    ];
    for (n, (kind, scene)) in scenes.into_iter().enumerate() {
        let root = alt_os::temp::tempdir().unwrap();
        let root = root.path().to_owned();
        std::fs::write(root.join("old"), b"old").unwrap();
        scene(&root);
        let directory = kind == "dir";
        let result = renamed_to_target(&root, directory);
        opened(&root.join("target"));
        assert_eq!(result, Ok(()), "scene {n}");
        assert_eq!(held(&root.join("target"), directory), "7");
        assert!(!root.join(".target.alt-claim").exists(), "scene {n}");
        assert_eq!(std::fs::read(root.join("old")).unwrap(), b"old");
    }
}

/// What is at a name and no claim tells of stays, and the rename is
/// refused. Scenes in even places are met by a directory, in odd ones by
/// a file.
fn what_no_claim_tells_of_is_never_cleared() {
    let scenes: [Scene; 10] = [
        // an empty directory, and an empty file, a user made
        |root| std::fs::create_dir(root.join("target")).unwrap(),
        |root| std::fs::write(root.join("target"), b"").unwrap(),
        // a placeholder that is not the one noted
        |root| {
            std::fs::create_dir(root.join("other")).unwrap();
            placeholder(&root.join("target"), true, None);
            claim(
                root,
                "dir",
                &root.join("old"),
                Some(&root.join("other")),
                true,
            );
        },
        // a user's empty file where the note was cut short
        |root| {
            std::fs::write(root.join("target"), b"").unwrap();
            claim(root, "file", &root.join("old"), None, false);
        },
        // a placeholder that something was put in
        |root| {
            placeholder(&root.join("target"), true, Some(b"kept"));
            claim(
                root,
                "dir",
                &root.join("old"),
                Some(&root.join("target")),
                true,
            );
        },
        |root| {
            placeholder(&root.join("target"), false, Some(b"kept"));
            claim(
                root,
                "file",
                &root.join("old"),
                Some(&root.join("target")),
                true,
            );
        },
        // a user's empty directory, with permission bits, where the
        // note tells of no inode
        |root| {
            std::fs::create_dir(root.join("target")).unwrap();
            claim(root, "dir", &root.join("old"), None, true);
        },
        // a placeholder whose source has no name of its own any more:
        // the rename happened, and this came after it
        |root| {
            std::fs::remove_file(root.join("old")).unwrap();
            placeholder(&root.join("target"), false, None);
            claim(root, "file", &root.join("old"), None, true);
        },
        // a file of the claim's name that is no claim
        |root| {
            std::fs::create_dir(root.join("target")).unwrap();
            std::fs::write(root.join(".target.alt-claim"), b"mine").unwrap();
        },
        // a hard link noted whose source has no name of its own any more
        |root| {
            std::fs::write(root.join("target"), b"kept").unwrap();
            claim(
                root,
                "link",
                &root.join("old"),
                Some(&root.join("target")),
                true,
            );
            std::fs::remove_file(root.join("old")).unwrap();
        },
    ];
    for (n, scene) in scenes.into_iter().enumerate() {
        let root = alt_os::temp::tempdir().unwrap();
        let root = root.path().to_owned();
        std::fs::write(root.join("old"), b"old").unwrap();
        scene(&root);
        let target = root.join("target");
        let before = std::fs::symlink_metadata(&target).unwrap().ino();
        let result = renamed_to_target(&root, n % 2 == 0);
        opened(&target);
        // a file that is no claim is no name another has taken
        let refused = match n {
            8 => ErrorKind::InvalidData,
            _ => ErrorKind::AlreadyExists,
        };
        assert_eq!(result, Err(refused), "scene {n}");
        assert_eq!(
            std::fs::symlink_metadata(&target).unwrap().ino(),
            before,
            "scene {n}"
        );
        match n {
            4 => assert_eq!(std::fs::read(target.join("kept")).unwrap(), b"kept"),
            5 | 9 => assert_eq!(std::fs::read(&target).unwrap(), b"kept"),
            8 => {
                let kept = std::fs::read(root.join(".target.alt-claim")).unwrap();
                assert_eq!(kept, b"mine");
            }
            _ => {}
        }
    }
}

/// A placeholder the note tells of by its inode is cleared whatever its
/// permission bits, which a file system such as FAT sets by itself, and
/// whether or not the source still has its own name: a rename that failed
/// as the source went leaves it so.
fn a_placeholder_noted_by_its_inode_is_cleared_by_it_alone() {
    let scenes: [(&str, u32, bool); 4] = [
        ("dir", 0o755, true),
        ("file", 0o644, true),
        ("dir", 0o0, false),
        ("file", 0o0, false),
    ];
    for (n, (kind, mode, kept)) in scenes.into_iter().enumerate() {
        let root = alt_os::temp::tempdir().unwrap();
        let root = root.path().to_owned();
        let directory = kind == "dir";
        let target = root.join("target");
        placeholder(&target, directory, None);
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode)).unwrap();
        claim(&root, kind, &root.join("old"), Some(&target), true);
        if kept {
            std::fs::write(root.join("old"), b"old").unwrap();
        }
        let result = renamed_to_target(&root, directory);
        opened(&target);
        assert_eq!(result, Ok(()), "scene {n}");
        assert_eq!(held(&target, directory), "7", "scene {n}");
        assert!(!root.join(".target.alt-claim").exists(), "scene {n}");
    }
}

tests![
    what_an_interrupted_rename_left_is_cleared_by_the_next,
    a_placeholder_noted_by_its_inode_is_cleared_by_it_alone,
    what_no_claim_tells_of_is_never_cleared,
];
