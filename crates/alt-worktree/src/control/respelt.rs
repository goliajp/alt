//! A directory of a working tree that is given another spelling of its
//! name where the two spellings are one name: it goes by way of a name
//! of its own, since a name moved onto itself keeps its spelling there.
//! That name is noted before the directory takes it, with the spelling
//! it is to have, so that a command cut short between the two steps
//! leaves nothing in the tree that the next one does not put right.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use super::note;

/// What begins the name a directory has on its way.
const ASIDE: &str = ".alt-respelt-";

/// The directory of the notes, in the one a workspace keeps its own in.
const NOTES: &str = "names-respelt.in";

/// A directory on its way to another spelling of its name.
pub struct Aside {
    aside: PathBuf,
    note: PathBuf,
    held: File,
}

impl Aside {
    /// Notes in `own`, the directory of a workspace, that the directory
    /// to be found at `to` goes there by way of the name returned, and
    /// holds the note. The note is on disk before this returns.
    pub fn note(own: &Path, to: &Path) -> io::Result<Aside> {
        let name = note::draw()?;
        let aside = to.with_file_name(format!("{ASIDE}{name}"));
        let content = to.as_os_str().as_bytes();
        let (note, held) = note::hold(&own.join(NOTES), &name, content, &|| {})?;
        Ok(Aside { aside, note, held })
    }

    /// The name the directory has between the two steps.
    pub fn path(&self) -> &Path {
        &self.aside
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        // what is still under the name on the way stays noted
        let there = self.aside.symlink_metadata().is_ok();
        note::done(&self.note, &self.held, !there);
    }
}

/// Gives the directories that commands cut short left on their way the
/// spelling they were to have, by the notes in `own`. Only what a note
/// names is touched, and only where it is a directory itself: a link is
/// not followed. What cannot be given its name stays noted, and is
/// returned: a line for each, each time, since nothing is to be written
/// where the directory was to be until it is there.
pub fn settle_left(own: &Path) -> Vec<String> {
    note::settle_left(&own.join(NOTES), false, &|note| {
        let (Some(name), Ok(to)) = (note.file_name(), std::fs::read(note)) else {
            return Ok(());
        };
        let to = PathBuf::from(OsStr::from_bytes(&to));
        let aside = to.with_file_name(format!("{ASIDE}{}", name.to_string_lossy()));
        settle_one(&aside, &to).map_err(|e| {
            format!(
                "error: '{}', a directory a command cut short left on its way to the name '{}', cannot be given that name: {e}\nhint: move what is at that name away and give the command again; or, once the directory is moved by hand, remove the note of it, '{}'\n",
                aside.display(),
                to.display(),
                note.display()
            )
        })
    })
}

/// Has the directory at `aside` take the name `to`, where nothing is.
/// One that is gone and one that is no directory itself are nobody's
/// to move.
fn settle_one(aside: &Path, to: &Path) -> io::Result<()> {
    use io::ErrorKind::{InvalidFilename, NotADirectory, NotFound};
    let none = |e: &io::Error| matches!(e.kind(), NotFound | NotADirectory | InvalidFilename);
    match aside.symlink_metadata() {
        Ok(found) if found.is_dir() => {}
        Ok(_) => return Ok(()),
        Err(e) if none(&e) => return Ok(()),
        Err(e) => return Err(e),
    }
    match to.symlink_metadata() {
        Err(e) if e.kind() == NotFound => std::fs::rename(aside, to),
        Err(e) => Err(e),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "the name is taken",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(own: &Path) -> usize {
        std::fs::read_dir(own.join(NOTES)).map_or(0, Iterator::count)
    }

    #[test]
    fn a_directory_left_on_its_way_takes_its_name_by_its_note_and_nothing_else_moves() {
        let dir = alt_os::temp::tempdir().unwrap();
        let (own, tree) = (dir.path().join("own"), dir.path().join("tree"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(tree.join("old")).unwrap();
        // both steps taken: nothing is left of the note
        let way = Aside::note(&own, &tree.join("new")).unwrap();
        assert_eq!(notes(&own), 1);
        std::fs::rename(tree.join("old"), way.path()).unwrap();
        // held by the one at it: nothing is settled
        assert!(settle_left(&own).is_empty() && way.path().is_dir());
        std::fs::rename(way.path(), tree.join("new")).unwrap();
        drop(way);
        assert!(!own.join(NOTES).exists());
        // cut short between the steps: the note stays, and is followed
        let way = Aside::note(&own, &tree.join("newer")).unwrap();
        let aside = way.path().to_owned();
        std::fs::rename(tree.join("new"), &aside).unwrap();
        std::fs::write(aside.join("kept"), "kept\n").unwrap();
        drop(way);
        assert_eq!(notes(&own), 1);
        // a name of the kind that no note tells of is somebody's
        let theirs = tree.join(format!("{ASIDE}0123456789abcdef"));
        std::fs::create_dir(&theirs).unwrap();
        assert!(settle_left(&own).is_empty());
        assert_eq!(std::fs::read(tree.join("newer/kept")).unwrap(), b"kept\n");
        assert!(!aside.exists() && theirs.is_dir() && !own.join(NOTES).exists());
    }

    #[test]
    fn what_cannot_take_its_name_is_told_of_and_a_link_is_not_followed() {
        let dir = alt_os::temp::tempdir().unwrap();
        let (own, tree) = (dir.path().join("own"), dir.path().join("tree"));
        std::fs::create_dir_all(own.join(NOTES)).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        let left = |drawn: &str, to: &Path| {
            std::fs::write(own.join(NOTES).join(drawn), to.as_os_str().as_bytes()).unwrap();
            to.with_file_name(format!("{ASIDE}{drawn}"))
        };
        // the name it was to have is taken
        let taken = left("0123456789abcdef", &tree.join("taken"));
        std::fs::create_dir(&taken).unwrap();
        std::fs::write(tree.join("taken"), "theirs\n").unwrap();
        // where it was is now a link to a directory of somebody's
        let (linked, elsewhere) = (left("1123456789abcdef", &tree.join("to")), tree.join("e"));
        std::fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
        // one that is gone
        left("2123456789abcdef", &tree.join("gone"));
        let told = settle_left(&own);
        assert_eq!(told.len(), 1, "{told:?}");
        let note = own.join(NOTES).join("0123456789abcdef");
        let named = [taken.display().to_string(), note.display().to_string()];
        assert!(named.iter().all(|path| told[0].contains(path)), "{told:?}");
        assert!(taken.is_dir() && linked.symlink_metadata().unwrap().is_symlink());
        assert!(!tree.join("to").exists() && elsewhere.is_dir());
        assert_eq!(notes(&own), 1);
        // told of each time, and done with once the name is free
        assert_eq!(settle_left(&own).len(), 1);
        std::fs::remove_file(tree.join("taken")).unwrap();
        assert!(settle_left(&own).is_empty());
        assert!(tree.join("taken").is_dir() && !own.join(NOTES).exists());
    }
}
