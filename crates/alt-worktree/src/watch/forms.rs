//! Whether a file system takes the two forms of a name, its letters put
//! together or taken apart, for one name. An event names a file in the
//! form it was given, which need not be the form the index has it in:
//! what is looked at again for the event is not the path of the index
//! then, and a tree on such a file system is not watched.

use std::io;
use std::path::Path;

use crate::control::{FORMS, FORMS_APART};

/// Whether the two forms of a name are one name in the directory `dir`:
/// asked with a file of this process, named by `own` after the process,
/// which is made where none is and removed again.
fn one_in(dir: &Path, own: &str) -> io::Result<bool> {
    let made = dir.join(format!("{FORMS}{own}"));
    std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&made)?;
    let reached = dir.join(format!("{FORMS_APART}{own}"));
    let one = reached.symlink_metadata().is_ok();
    std::fs::remove_file(made)?;
    Ok(one)
}

/// Removes from the root of a tree the files processes that are gone
/// left there to ask with: each empty, and named after its process and
/// what that drew.
fn sweep(root: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let owner = name.to_str().and_then(|name| name.strip_prefix(FORMS));
        let owner = owner.and_then(|rest| rest.split_once('-'));
        let left = owner.is_some_and(|(pid, drawn)| {
            drawn.len() == 16 && pid.parse().is_ok_and(crate::control::gone)
        });
        if left && entry.metadata().is_ok_and(|m| m.is_file() && m.len() == 0) {
            // another process may be sweeping at the same moment
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// Whether the two forms of a name are one name where the tree at
/// `root` is. Asked in its control directory, with a file of this
/// process; where that is no directory, as for a parallel workspace, at
/// the root itself, with a file whose name is drawn for the question
/// and is no name kept from the tree.
pub(crate) fn one(root: &Path) -> io::Result<bool> {
    let control = root.join(".alt");
    let id = std::process::id();
    if control.is_dir() {
        return one_in(&control, &id.to_string());
    }
    sweep(root)?;
    let mut drawn = [0u8; 8];
    alt_os::random::fill(&mut drawn);
    let drawn: String = drawn.iter().map(|byte| format!("{byte:02x}")).collect();
    one_in(root, &format!("{id}-{drawn}"))
}

#[cfg(test)]
mod tests {
    use crate::control::FORMS;

    #[test]
    fn the_forms_of_a_name_are_two_names_where_names_are_bytes() {
        let dir = alt_os::temp::tempdir().unwrap();
        let apart = dir.path().join("a\u{308}");
        std::fs::write(dir.path().join("\u{e4}"), "").unwrap();
        // the file system the tests run on tells of itself
        let one = apart.symlink_metadata().is_ok();
        std::fs::create_dir(dir.path().join(".alt")).unwrap();
        assert_eq!(super::one(dir.path()).unwrap(), one);
        assert!(
            std::fs::read_dir(dir.path().join(".alt"))
                .unwrap()
                .next()
                .is_none()
        );
        // and so where the control directory is a file
        let tree = dir.path().join("tree");
        std::fs::create_dir(&tree).unwrap();
        std::fs::write(tree.join(".alt"), "elsewhere\n").unwrap();
        assert_eq!(super::one(&tree).unwrap(), one);
        let left: Vec<_> = std::fs::read_dir(&tree).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        // what a process that is gone left there goes, and nothing like it
        // an id no process has: the kernel gives out none so great. None
        // is made to end here: a child made beside tests that hold locks
        // holds them too for a moment
        let dead = i32::MAX as u32 - 7;
        assert!(crate::control::gone(dead));
        let stale = tree.join(format!("{FORMS}{dead}-0123456789abcdef"));
        let kept = [
            tree.join(format!("{FORMS}{dead}-short")),
            tree.join(format!("{FORMS}{}-0123456789abcdef", std::process::id())),
            tree.join(format!("{FORMS}{dead}-0123456789abcdee")),
        ];
        for path in kept.iter().chain([&stale]) {
            std::fs::write(path, "").unwrap();
        }
        std::fs::write(&kept[2], "somebody's").unwrap();
        assert_eq!(super::one(&tree).unwrap(), one);
        assert!(!stale.exists());
        assert!(kept.iter().all(|path| path.exists()));
    }
}
