//! A directory made in a working tree to ask the file system in how it
//! takes names. Its name begins as every such name does and ends in what
//! was drawn for it, and it is noted, in the directory the workspace
//! keeps what is its own in, before it is made: a note is the file named
//! by what was drawn, holds the place of the directory, and is locked by
//! the process that asks for as long as it does. A scan passes over what
//! a note tells of, and what a process that is gone left is found by its
//! note, which nothing holds any longer. Nothing in a tree is alt's by
//! its name alone: what no note tells of is the tree's. And the mark by
//! which a directory folds case for itself, where a file system has its
//! directories fold case one by one.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use alt_os::sys;

/// What begins the name of a directory made in a tree to ask in.
const AMONG: &str = ".alt-asked-";

/// The directory of the notes, in the one a workspace keeps its own in.
const NOTES: &str = "names-asked.in";

/// Whether `drawn` is what ends such a name: sixteen digits of base
/// sixteen, in lower case.
fn drawn(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `name`, found in a tree, may be a name of this kind.
pub(crate) fn named_so(name: &[u8]) -> bool {
    name.strip_prefix(AMONG.as_bytes())
        .and_then(|rest| std::str::from_utf8(rest).ok())
        .is_some_and(drawn)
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
        let mut bytes = [0u8; 8];
        alt_os::random::fill(&mut bytes);
        let name: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let dir = within.join(format!("{AMONG}{name}"));
        let notes = own.join(NOTES);
        loop {
            match std::fs::create_dir(&notes) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
            let note = notes.join(&name);
            let mut new = File::options();
            let held = match new.write(true).create_new(true).open(&note) {
                Ok(held) => held,
                // a command that cleared its own took the empty directory away
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            while let Err(e) = sys::flock(&held, sys::LOCK_EX) {
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(e);
                }
            }
            io::Write::write_all(&mut &held, dir.as_os_str().as_bytes())?;
            held.sync_all()?;
            File::open(&notes)?.sync_all()?;
            // one that clears what is left may have taken the note for such
            // before it was held
            let there = note.symlink_metadata().ok().map(|m| (m.dev(), m.ino()));
            let ours = held.metadata()?;
            if there == Some((ours.dev(), ours.ino())) {
                return Ok(Among { dir, note, held });
            }
        }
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
        // closed alone, the note would stay held by a child made just now
        let _ = alt_os::lock::release(&self.held);
        match std::fs::remove_dir(&self.dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return,
            _ => {}
        }
        // the note goes once the directory has: what could not be removed
        // is left to the next command, told of by its note
        let _ = std::fs::remove_file(&self.note);
        // other notes may be there, of commands that ask now
        let _ = self.note.parent().map(std::fs::remove_dir);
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
    let name = note.file_name()?.to_str().filter(|name| drawn(name))?;
    let place = PathBuf::from(OsString::from_vec(std::fs::read(note).ok()?));
    let named = format!("{AMONG}{name}");
    (place.file_name()? == named.as_str()).then_some(place)
}

/// Removes the directories that commands cut short left in a tree to
/// ask in, by the notes in `own`: each is the directory its note names,
/// with the empty files such a command made in it. Nothing else is
/// removed, and nothing is looked for in the tree. What cannot be
/// removed stays noted, and is told of: a line for each, with its place.
pub fn clear_left(own: &Path) -> Vec<String> {
    let mut told = Vec::new();
    let notes = own.join(NOTES);
    let Ok(listing) = std::fs::read_dir(&notes) else {
        return told;
    };
    for note in listing.flatten() {
        let note = note.path();
        let named = note.file_name().and_then(|name| name.to_str());
        if !named.is_some_and(drawn) {
            continue;
        }
        let Ok(held) = File::open(&note) else {
            continue;
        };
        // held by the command that asks for as long as it lives
        if sys::flock(&held, sys::LOCK_EX | sys::LOCK_NB).is_err() {
            continue;
        }
        let cleared = match place_of(&note) {
            Some(left) => clear_one(&left).map_err(|e| (left, e)),
            None => Ok(()),
        };
        match cleared {
            Ok(()) => drop(std::fs::remove_file(&note)),
            Err((left, e)) => told.push(format!(
                "warning: '{}', which a command cut short made to ask the file system in, could not be removed: {e}\n",
                left.display()
            )),
        }
        let _ = alt_os::lock::release(&held);
    }
    // a command that asks now may have put its note there
    let _ = std::fs::remove_dir(&notes);
    told
}

/// Removes the directory at `left`, which a command made to ask in,
/// with the empty files it made there. One that is gone, or that holds
/// what no such command made, is nobody's to remove.
fn clear_one(left: &Path) -> io::Result<()> {
    let none = |e: &io::Error| {
        matches!(
            e.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        )
    };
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

/// Whether the directory at `dir` is marked to fold case; `None` where
/// its file system has no such mark on any directory. A directory that
/// cannot be opened to be asked, and one whose file system answers the
/// question with an error of its own, are taken to have none: how names
/// are taken there is then told by asking with names.
#[cfg(target_os = "linux")]
pub fn mark_of(dir: &Path) -> Option<bool> {
    use std::os::fd::AsRawFd;
    // FS_IOC_GETFLAGS, and FS_CASEFOLD_FL among the flags it gives
    const FLAGS: alt_os::sys::c_ulong = 0x8008_6601;
    const CASEFOLD: alt_os::sys::c_long = 0x4000_0000;
    // ENOTTY, ENOSYS, EOPNOTSUPP
    const NO_FLAGS: [i32; 3] = [25, 38, 95];
    let Ok(dir) = std::fs::File::open(dir) else {
        return Some(false);
    };
    let mut flags: alt_os::sys::c_long = 0;
    // SAFETY: the request writes the flags through the pointer, which is
    // to a long that lives through the call
    let told = unsafe { alt_os::sys::ioctl(dir.as_raw_fd(), FLAGS, &raw mut flags) };
    if told == 0 {
        return Some(flags & CASEFOLD != 0);
    }
    let code = std::io::Error::last_os_error().raw_os_error();
    match code.is_some_and(|code| NO_FLAGS.contains(&code)) {
        true => None,
        false => Some(false),
    }
}

/// No file system here marks its directories.
#[cfg(not(target_os = "linux"))]
pub fn mark_of(_: &Path) -> Option<bool> {
    None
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

    #[test]
    fn what_is_left_goes_by_its_note_and_what_cannot_go_is_told_of_and_stays_noted() {
        let dir = alt_os::temp::tempdir().unwrap();
        let (own, tree) = (dir.path().join("own"), dir.path().join("tree"));
        std::fs::create_dir_all(own.join(NOTES)).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        let left = |drawn: &str, at: &Path| {
            let place = at.join(format!("{AMONG}{drawn}"));
            std::fs::write(own.join(NOTES).join(drawn), place.as_os_str().as_bytes()).unwrap();
            place
        };
        // one a command made, with an empty file of its own
        let made = left("0123456789abcdef", &tree);
        std::fs::create_dir(&made).unwrap();
        std::fs::write(made.join("a"), "").unwrap();
        // one with what no command made, one that is gone, one beneath a file
        let theirs = left("1123456789abcdef", &tree);
        std::fs::create_dir(&theirs).unwrap();
        std::fs::write(theirs.join("mine"), "mine\n").unwrap();
        left("2123456789abcdef", &tree);
        left("3123456789abcdef", &made.join("a"));
        // one whose place cannot be read: a name no file system takes
        let long = tree.join("n".repeat(300));
        let unread = left("4123456789abcdef", &long);
        // and what is no note: a name not drawn, and a note of another place
        std::fs::write(own.join(NOTES).join("7-0123"), made.as_os_str().as_bytes()).unwrap();
        std::fs::write(
            own.join(NOTES).join("5123456789abcdef"),
            theirs.as_os_str().as_bytes(),
        )
        .unwrap();
        let told = clear_left(&own);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains(&unread.display().to_string()), "{told:?}");
        assert!(!made.exists());
        assert_eq!(std::fs::read(theirs.join("mine")).unwrap(), b"mine\n");
        let mut kept: Vec<_> = notes(&own)
            .iter()
            .map(|n| n.file_name().unwrap().to_owned())
            .collect();
        kept.sort();
        assert_eq!(kept, ["4123456789abcdef", "7-0123"]);
        assert_eq!(noted(&own), HashSet::from([unread]));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_directory_that_cannot_be_asked_is_taken_to_have_no_mark() {
        let dir = alt_os::temp::tempdir().unwrap();
        assert_ne!(super::mark_of(dir.path()), Some(true));
        // nothing to open
        assert_eq!(super::mark_of(&dir.path().join("absent")), Some(false));
        // a file system that has no such mark says so of every directory
        assert_eq!(super::mark_of(std::path::Path::new("/proc")), None);
    }
}
