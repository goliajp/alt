//! A directory made in a working tree to ask the file system in how it
//! takes names. Its name begins as every such name does and ends in what
//! was drawn for it, and it is noted, in the directory the workspace
//! keeps what is its own in, before it is made: a note is the file named
//! by what was drawn, holds the place of the directory, and is locked by
//! the process that asks for as long as it does. A scan passes over what
//! a note tells of, and what a process that is gone left is found by its
//! note, which nothing holds any longer. Nothing in a tree is alt's by
//! its name alone: what no note tells of is the tree's.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use super::note;

/// What begins the name of a directory made in a tree to ask in.
const AMONG: &str = ".alt-asked-";

/// The directory of the notes, in the one a workspace keeps its own in.
const NOTES: &str = "names-asked.in";

/// Whether `name`, found in a tree, may be a name of this kind.
pub(crate) fn named_so(name: &[u8]) -> bool {
    name.strip_prefix(AMONG.as_bytes())
        .and_then(|rest| std::str::from_utf8(rest).ok())
        .is_some_and(note::drawn)
}

/// The directory the workspace whose tree is at `root` keeps what is
/// its own in: its `.alt`, or for a parallel workspace, whose `.alt` is
/// a file that names the store and the workspace, the directory the
/// store has for it. `None` where the tree has neither.
pub fn own_of(root: &Path) -> Option<PathBuf> {
    let control = root.join(".alt");
    if control.is_dir() {
        return Some(control);
    }
    let marker = std::fs::read_to_string(&control).ok()?;
    let mut lines = marker.lines();
    let (store, name) = (lines.next()?, lines.next()?);
    Some(Path::new(store).join(".alt/workspaces").join(name))
}

/// A directory to ask in, noted and, once [`made`](Among::make), there.
pub struct Among {
    dir: PathBuf,
    note: PathBuf,
    /// locked for as long as the question is asked
    held: File,
}

impl Among {
    /// Notes in `own`, the directory of a workspace, a directory to be
    /// made in `within`, and holds the note. The note is on disk before
    /// this returns.
    pub fn note(own: &Path, within: &Path) -> io::Result<Among> {
        Among::noted(own, within, &|| {})
    }

    /// [`note`](Self::note), with `made` called each time the note is
    /// made and not held yet.
    fn noted(own: &Path, within: &Path, made: &dyn Fn()) -> io::Result<Among> {
        let name = note::draw()?;
        let dir = within.join(format!("{AMONG}{name}"));
        let content = dir.as_os_str().as_bytes();
        let (note, held) = note::hold(&own.join(NOTES), &name, content, made)?;
        Ok(Among { dir, note, held })
    }

    /// Makes the directory, where nothing is: a name that is taken is
    /// somebody's, and is not touched.
    pub fn make(&self) -> io::Result<()> {
        std::fs::create_dir(&self.dir)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Among {
    fn drop(&mut self) {
        // the note goes once the directory has: what could not be removed
        // is left to the next command, told of by its note
        let gone = match std::fs::remove_dir(&self.dir) {
            Err(e) => e.kind() == io::ErrorKind::NotFound,
            Ok(()) => true,
        };
        note::done(&self.note, &self.held, gone);
    }
}

/// Whether `name`, found at `path` in the tree at `root`, is a directory
/// a command made to ask in.
pub(crate) fn is_noted(root: &Path, path: &Path, name: &[u8]) -> bool {
    named_so(name) && own_of(root).is_some_and(|own| noted(&own).contains(path))
}

/// The names in the tree at `root` that a scan passes over as no part of
/// it: those its notes tell of, read once a name of the kind is met.
pub(crate) struct Noted<'r> {
    root: &'r Path,
    places: std::sync::OnceLock<HashSet<PathBuf>>,
}

impl<'r> Noted<'r> {
    pub(crate) fn of(root: &'r Path) -> Self {
        Noted {
            root,
            places: std::sync::OnceLock::new(),
        }
    }

    /// Whether `name`, in the directory `dir` of the tree, is a
    /// directory a command made to ask in.
    pub(crate) fn has(&self, dir: &[u8], name: &[u8]) -> bool {
        if !named_so(name) {
            return false;
        }
        let read = || own_of(self.root).map(|own| noted(&own)).unwrap_or_default();
        let at = self.root.join(std::ffi::OsStr::from_bytes(dir));
        let at = at.join(std::ffi::OsStr::from_bytes(name));
        self.places.get_or_init(read).contains(&at)
    }
}

/// What the notes in `own` tell of that is in the tree now: the places
/// of the directories made to ask in, by commands that ask now or were
/// cut short.
pub(crate) fn noted(own: &Path) -> HashSet<PathBuf> {
    let mut places = HashSet::new();
    let Ok(notes) = std::fs::read_dir(own.join(NOTES)) else {
        return places;
    };
    for note in notes.flatten() {
        if let Some(place) = place_of(&note.path()) {
            places.insert(place);
        }
    }
    places
}

/// The place the note at `note` tells of: a directory whose name ends
/// in the name of the note. `None` for any other file.
fn place_of(note: &Path) -> Option<PathBuf> {
    let name = note
        .file_name()?
        .to_str()
        .filter(|name| note::drawn(name))?;
    let place = PathBuf::from(OsString::from_vec(std::fs::read(note).ok()?));
    let named = format!("{AMONG}{name}");
    (place.file_name()? == named.as_str()).then_some(place)
}

/// Removes the directories that commands cut short left in a tree to
/// ask in, by the notes in `own`: each is the directory its note names,
/// with the empty files such a command made in it. Nothing else is
/// removed, and nothing is looked for in the tree. What cannot be
/// reached stays noted, and is told of once: a line with its place, the
/// note, and how the note is done with.
pub fn clear_left(own: &Path) -> Vec<String> {
    note::settle_left(&own.join(NOTES), true, &|note| {
        let Some(left) = place_of(note) else {
            return Ok(());
        };
        clear_one(&left).map_err(|e| {
            format!(
                "warning: '{}', which a command cut short made to ask the file system in, could not be removed: {e}\nhint: it is removed by the next command that can reach it; where nothing is there any more, remove the note of it, '{}'\n",
                left.display(),
                note.display()
            )
        })
    })
}

/// Removes the directory at `left`, which a command made to ask in,
/// with the empty files it made there. One that is gone or cannot be
/// there, one that is no directory itself, as a link to one is not, and
/// one that holds what no such command made are nobody's to remove.
fn clear_one(left: &Path) -> io::Result<()> {
    let none = |e: &io::Error| {
        use io::ErrorKind::{InvalidFilename, NotADirectory, NotFound};
        matches!(e.kind(), NotFound | NotADirectory | InvalidFilename)
    };
    match left.symlink_metadata() {
        Ok(found) if found.is_dir() => {}
        Ok(_) => return Ok(()),
        Err(e) if none(&e) => return Ok(()),
        Err(e) => return Err(e),
    }
    let listing = match std::fs::read_dir(left) {
        Ok(listing) => listing,
        Err(e) if none(&e) => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in listing {
        let entry = entry?;
        if entry.metadata()?.len() == 0 && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    match std::fs::remove_dir(left) {
        Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty || none(&e) => Ok(()),
        removed => removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(own: &Path) -> Vec<PathBuf> {
        let listed = std::fs::read_dir(own.join(NOTES));
        listed.map_or_else(|_| Vec::new(), |l| l.flatten().map(|e| e.path()).collect())
    }

    #[test]
    fn a_directory_asked_in_is_noted_while_it_is_there_and_gone_with_its_note() {
        let dir = alt_os::temp::tempdir().unwrap();
        let (own, tree) = (dir.path().join("own"), dir.path().join("tree"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        let asked = Among::note(&own, &tree).unwrap();
        assert!(!asked.dir().exists());
        assert_eq!(noted(&own), HashSet::from([asked.dir().to_owned()]));
        asked.make().unwrap();
        // held by the one that asks: nothing of it is cleared
        assert!(clear_left(&own).is_empty());
        assert!(asked.dir().is_dir() && notes(&own).len() == 1);
        let name = asked.dir().file_name().unwrap().to_owned();
        assert!(named_so(name.as_bytes()));
        drop(asked);
        assert!(!tree.join(name).exists() && !own.join(NOTES).exists());
    }

    /// A tree and the directory of its workspace, with the directory of
    /// the notes there.
    fn noted_in() -> (alt_os::temp::TempDir, PathBuf, PathBuf) {
        let dir = alt_os::temp::tempdir().unwrap();
        let (own, tree) = (dir.path().join("own"), dir.path().join("tree"));
        std::fs::create_dir_all(own.join(NOTES)).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        (dir, own, tree)
    }

    /// Notes under `drawn` a directory left in `at`, and returns its place.
    fn left(own: &Path, drawn: &str, at: &Path) -> PathBuf {
        let place = at.join(format!("{AMONG}{drawn}"));
        std::fs::write(own.join(NOTES).join(drawn), place.as_os_str().as_bytes()).unwrap();
        place
    }

    fn kept(own: &Path) -> Vec<OsString> {
        let mut kept: Vec<_> = notes(own)
            .iter()
            .map(|n| n.file_name().unwrap().to_owned())
            .collect();
        kept.sort();
        kept
    }

    #[test]
    fn what_is_left_goes_by_its_note_and_nothing_else_does() {
        let (_dir, own, tree) = noted_in();
        // one a command made, with an empty file of its own
        let made = left(&own, "0123456789abcdef", &tree);
        std::fs::create_dir(&made).unwrap();
        std::fs::write(made.join("a"), "").unwrap();
        // one with what no command made, one that is gone, one beneath a file
        let theirs = left(&own, "1123456789abcdef", &tree);
        std::fs::create_dir(&theirs).unwrap();
        std::fs::write(theirs.join("mine"), "mine\n").unwrap();
        left(&own, "2123456789abcdef", &tree);
        left(&own, "3123456789abcdef", &made.join("a"));
        // one whose place cannot be: a name no file system takes
        left(&own, "4123456789abcdef", &tree.join("n".repeat(300)));
        // one whose name is now a link to a directory of somebody's
        let (linked, elsewhere) = (
            left(&own, "8123456789abcdef", &tree),
            tree.join("elsewhere"),
        );
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("empty"), "").unwrap();
        std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
        // and what is no note: a name not drawn, and a note of another place
        std::fs::write(own.join(NOTES).join("7-0123"), made.as_os_str().as_bytes()).unwrap();
        let other = own.join(NOTES).join("5123456789abcdef");
        std::fs::write(other, theirs.as_os_str().as_bytes()).unwrap();
        assert!(clear_left(&own).is_empty());
        assert!(!made.exists());
        assert_eq!(std::fs::read(theirs.join("mine")).unwrap(), b"mine\n");
        // the link is as it was, and so is what it leads to
        assert!(
            linked.symlink_metadata().unwrap().is_symlink() && elsewhere.join("empty").exists()
        );
        assert_eq!(kept(&own), ["7-0123"]);
    }

    #[test]
    fn what_cannot_be_reached_is_told_of_once_and_stays_noted() {
        let (_dir, own, tree) = noted_in();
        // beneath a link to itself
        std::os::unix::fs::symlink("round", tree.join("round")).unwrap();
        let unread = left(&own, "6123456789abcdef", &tree.join("round"));
        let told = clear_left(&own);
        assert_eq!(told.len(), 1, "{told:?}");
        let note = own.join(NOTES).join("6123456789abcdef");
        let both = [unread.display().to_string(), note.display().to_string()];
        assert!(both.iter().all(|path| told[0].contains(path)), "{told:?}");
        assert_eq!(kept(&own), ["6123456789abcdef", "6123456789abcdef.told"]);
        assert_eq!(noted(&own), HashSet::from([unread]));
        // told of once, and done with once the place can be reached
        assert!(clear_left(&own).is_empty());
        std::fs::remove_file(tree.join("round")).unwrap();
        assert!(clear_left(&own).is_empty());
        assert!(!own.join(NOTES).exists());
        // a note somebody removed, as the line told: nothing stays of it
        std::fs::create_dir(own.join(NOTES)).unwrap();
        std::fs::write(note.with_extension("told"), "").unwrap();
        assert!(clear_left(&own).is_empty());
        assert!(!own.join(NOTES).exists());
    }

    #[test]
    fn a_note_taken_for_one_left_before_it_is_held_is_made_again() {
        let dir = alt_os::temp::tempdir().unwrap();
        let (own, tree) = (dir.path().join("own"), dir.path().join("tree"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        let cleared = std::cell::Cell::new(0);
        let asked = Among::noted(&own, &tree, &|| {
            // another command clears what it takes for left, once
            if cleared.replace(cleared.get() + 1) == 0 {
                assert!(clear_left(&own).is_empty());
                assert!(!own.join(NOTES).exists());
            }
        });
        let asked = asked.unwrap();
        assert_eq!(cleared.get(), 2);
        assert_eq!(noted(&own), HashSet::from([asked.dir().to_owned()]));
    }
}
