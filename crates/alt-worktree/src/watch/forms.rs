//! Whether a file system takes the two forms of a name, its letters put
//! together or taken apart, for one name. An event names a file in the
//! form it was given, which need not be the form the index has it in:
//! what is looked at again for the event is not the path of the index
//! then, and a tree on such a file system is not watched.

use std::io;
use std::path::Path;

use crate::control::{FORMS, FORMS_APART};

/// Whether the two forms of a name are one name in the directory `dir`.
fn one_in(dir: &Path) -> io::Result<bool> {
    let id = std::process::id();
    let made = dir.join(format!("{FORMS}{id}"));
    std::fs::write(&made, "")?;
    let reached = dir.join(format!("{FORMS_APART}{id}"));
    let one = reached.symlink_metadata().is_ok();
    std::fs::remove_file(made)?;
    Ok(one)
}

/// Whether the two forms of a name are one name where the tree at
/// `root` is. Asked in its control directory, with a file of this
/// process; where that is no directory, as for a parallel workspace, in
/// the directory a command asks the file system in, held as a command
/// holds it.
pub(crate) fn one(root: &Path) -> io::Result<bool> {
    let control = root.join(".alt");
    if control.is_dir() {
        return one_in(&control);
    }
    let held = std::fs::File::open(root)?;
    alt_os::sys::flock(&held, alt_os::sys::LOCK_EX)?;
    let asked = root.join(crate::NAMES_ASKED);
    match std::fs::create_dir(&asked) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let one = one_in(&asked);
    // one a command cut short left holds more, and stays for the next
    let _ = std::fs::remove_dir(&asked);
    one
}

#[cfg(test)]
mod tests {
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
        assert!(!tree.join(crate::NAMES_ASKED).exists());
    }
}
