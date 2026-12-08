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

/// Whether the two forms of a name are one name where the tree at
/// `root` is. Asked in its control directory, with a file of this
/// process; where that is no directory, as for a parallel workspace, in
/// a directory made at the root for the question, noted where the
/// workspace keeps what is its own: a scan passes over it, and what a
/// process that is gone left of it is cleared by its note.
pub(crate) fn one(root: &Path) -> io::Result<bool> {
    let control = root.join(".alt");
    let id = std::process::id().to_string();
    if control.is_dir() {
        return one_in(&control, &id);
    }
    let own = crate::control::asked::own_of(root).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "the workspace names no directory of its own to ask in",
        )
    })?;
    let asked = crate::control::asked::Among::note(&own, root)?;
    asked.make()?;
    one_in(asked.dir(), &id)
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
        // and so where the control directory is a file: asked in a
        // directory of its own, of which nothing is left
        let (tree, store) = (dir.path().join("tree"), dir.path().join("store"));
        let own = store.join(".alt/workspaces/ws");
        std::fs::create_dir(&tree).unwrap();
        std::fs::create_dir_all(&own).unwrap();
        let marker = format!("{}\nws\n", store.display());
        std::fs::write(tree.join(".alt"), marker).unwrap();
        assert_eq!(super::one(&tree).unwrap(), one);
        let left: Vec<_> = std::fs::read_dir(&tree).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(std::fs::read_dir(&own).unwrap().next().is_none());
    }

    #[test]
    #[ignore = "needs ALT_CASEFOLD_DIR: a directory on ext4 with casefold, which takes the two forms of a name for one"]
    fn the_forms_of_a_name_are_one_name_on_a_casefold_file_system() {
        let place = std::env::var_os("ALT_CASEFOLD_DIR").expect("ALT_CASEFOLD_DIR");
        let dir = alt_os::temp::tempdir_in(place).unwrap();
        std::fs::create_dir(dir.path().join(".alt")).unwrap();
        assert!(super::one(dir.path()).unwrap());
    }
}
