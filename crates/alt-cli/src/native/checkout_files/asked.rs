//! The directory a command asks the file system in which names are one
//! name: one alt makes for the question, empty, where names are taken
//! as in the directory asked about. It is made in the directory the
//! workspace keeps what is its own in where that is of the same kind,
//! and else in the directory asked about itself, under a name drawn for
//! this one question and noted before it is made. Nothing in a working
//! tree is alt's by its name: a scan passes over what a note tells of,
//! and what a command cut short left is found by its note.

use std::collections::HashMap;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;

use super::*;

/// A directory to ask the file system in which names are one name.
pub(super) struct Asked {
    dir: PathBuf,
    kept: Kept,
}

enum Kept {
    /// in the directory of the workspace, this command's alone while the
    /// lock is held: another that asks there waits
    Own { _held: crate::locked::Lock },
    /// in the tree, with the note that tells of it; gone with it
    Among {
        _noted: alt_worktree::control::asked::Among,
    },
}

impl Asked {
    /// An empty directory in `own`, the directory of the workspace; one
    /// left there by a command cut short is cleared first.
    pub(super) fn own(own: &Path) -> Res<Self> {
        let dir = own.join("names-asked");
        let held = std::fs::File::create(dir.with_extension("lock"))?;
        let held = crate::locked::Lock::wait(held)?;
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                std::fs::remove_dir_all(&dir)?;
                std::fs::create_dir(&dir)?;
            }
            made => made?,
        }
        let kept = Kept::Own { _held: held };
        Ok(Asked { dir, kept })
    }

    /// An empty directory in `within`, a directory of the tree, noted
    /// in `own` before it is made. Its name is drawn anew each time, and
    /// is no name alt keeps to itself: one that is taken is not touched.
    pub(super) fn among(own: &Path, within: &Path) -> Res<Self> {
        let noted = alt_worktree::control::asked::Among::note(own, within)?;
        crash_point!("asked among:noted");
        noted.make()?;
        Ok(Asked {
            dir: noted.dir().to_owned(),
            kept: Kept::Among { _noted: noted },
        })
    }

    /// `names` in groups of those that are one name here.
    pub(super) fn grouped<'n>(
        &self,
        names: impl Iterator<Item = &'n [u8]>,
    ) -> Res<Vec<Vec<&'n [u8]>>> {
        let mut made = Vec::new();
        let groups = self.made_of(names, &mut made);
        crash_point!("names asked");
        // what was made goes, also where a name could not be made
        let removed = made.iter().try_for_each(std::fs::remove_file);
        let groups = groups?;
        removed?;
        Ok(groups)
    }

    /// Makes a file for each of `names` that is no name of one made
    /// already, each put in `made`, and groups the names by their files.
    fn made_of<'n>(
        &self,
        names: impl Iterator<Item = &'n [u8]>,
        made: &mut Vec<PathBuf>,
    ) -> std::io::Result<Vec<Vec<&'n [u8]>>> {
        let mut groups: Vec<Vec<&[u8]>> = Vec::new();
        let mut of: HashMap<u64, usize> = HashMap::new();
        for name in names {
            let path = self.dir.join(std::ffi::OsStr::from_bytes(name));
            let mut new = std::fs::File::options();
            let file = match new.write(true).create_new(true).open(&path) {
                Ok(new) => {
                    made.push(path);
                    new.metadata()?.ino()
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    path.symlink_metadata()?.ino()
                }
                Err(e) => return Err(e),
            };
            let at = *of.entry(file).or_insert(groups.len());
            if at == groups.len() {
                groups.push(Vec::new());
            }
            groups[at].push(name);
        }
        Ok(groups)
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        // one in the tree goes with its note
        if let Kept::Own { .. } = self.kept {
            let _ = std::fs::remove_dir(&self.dir);
        }
    }
}

/// Removes what commands cut short left in the tree to ask in, by the
/// notes in `own`, the directory of the workspace: what cannot be
/// removed is told of and stays noted, and the command goes on. And
/// gives a directory one left on its way to another spelling of its
/// name that spelling: where it cannot be given, the command is
/// refused, since what it would write where the directory was to be
/// would go into another, which may take names otherwise.
pub(in crate::native) fn clear_left(own: &Path) -> Res<()> {
    use alt_worktree::control::{asked, respelt};
    for told in asked::clear_left(own) {
        crate::diagnostics::emit(told.as_bytes())?;
    }
    match respelt::settle_left(own).concat() {
        left if left.is_empty() => Ok(()),
        left => Err(said::refused(&left, 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_cannot_be_made_leaves_nothing_of_the_question_in_the_tree() {
        let dir = alt_os::temp::tempdir().unwrap();
        let (own, tree) = (dir.path().join("own"), dir.path().join("tree"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        let asked = Asked::among(&own, &tree).unwrap();
        // no file system takes a name so long
        let long = "n".repeat(300);
        let names: [&[u8]; 3] = [b"a", b"A", long.as_bytes()];
        assert!(asked.grouped(names.into_iter()).is_err());
        assert!(std::fs::read_dir(&asked.dir).unwrap().next().is_none());
        drop(asked);
        assert!(std::fs::read_dir(&tree).unwrap().next().is_none());
        assert!(!own.join("names-asked.in").exists());
    }
}
