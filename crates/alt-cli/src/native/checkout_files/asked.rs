//! The directory a command asks the file system in which names are one
//! name: one alt makes for the question, empty, where names are taken
//! as in the directory asked about. It is made in the directory the
//! workspace keeps what is its own in where that is of the same kind,
//! and else in the directory asked about itself, under a name drawn for
//! this one question. Nothing in a working tree is alt's by its name: a
//! directory made there is noted first, by the place it is made at, and
//! what a command cut short left is found by its note and by no name.

use std::collections::HashMap;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;

use super::*;

/// What starts the name of a directory made in the tree to ask in.
const AMONG: &str = ".alt-asked-";

/// A directory to ask the file system in which names are one name.
pub(super) struct Asked {
    dir: PathBuf,
    kept: Kept,
}

enum Kept {
    /// in the directory of the workspace, this command's alone while the
    /// lock is held: another that asks there waits
    Own { _held: std::fs::File },
    /// in the tree, with the note that tells of it
    Among(PathBuf),
}

/// Where the notes of the directories made in the tree are kept, in the
/// directory `own` of a workspace.
fn notes(own: &Path) -> PathBuf {
    own.join("names-asked.in")
}

impl Asked {
    /// An empty directory in `own`, the directory of the workspace; one
    /// left there by a command cut short is cleared first.
    pub(super) fn own(own: &Path) -> Res<Self> {
        let dir = own.join("names-asked");
        let held = std::fs::File::create(dir.with_extension("lock"))?;
        loop {
            match alt_os::sys::flock(&held, alt_os::sys::LOCK_EX) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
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
        let mut drawn = [0u8; 8];
        alt_os::random::fill(&mut drawn);
        let drawn: String = drawn.iter().map(|byte| format!("{byte:02x}")).collect();
        let dir = within.join(format!("{AMONG}{drawn}"));
        let notes = notes(own);
        match std::fs::create_dir(&notes) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        let note = notes.join(format!("{}-{drawn}", std::process::id()));
        std::fs::write(&note, dir.as_os_str().as_bytes())?;
        crash_point!("asked among:noted");
        let asked = Asked {
            dir,
            kept: Kept::Among(note),
        };
        std::fs::create_dir(&asked.dir)?;
        Ok(asked)
    }

    /// `names` in groups of those that are one name here.
    pub(super) fn grouped<'n>(
        &self,
        names: impl Iterator<Item = &'n [u8]>,
    ) -> Res<Vec<Vec<&'n [u8]>>> {
        let mut groups: Vec<Vec<&[u8]>> = Vec::new();
        let mut of: HashMap<u64, usize> = HashMap::new();
        let mut made = Vec::new();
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
                Err(e) => return Err(e.into()),
            };
            let at = *of.entry(file).or_insert(groups.len());
            if at == groups.len() {
                groups.push(Vec::new());
            }
            groups[at].push(name);
        }
        crash_point!("names asked");
        for path in made {
            std::fs::remove_file(path)?;
        }
        Ok(groups)
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.dir);
        if let Kept::Among(note) = &self.kept {
            let _ = std::fs::remove_file(note);
            // other notes may be there, of commands that ask now
            let _ = note.parent().map(std::fs::remove_dir);
        }
    }
}

/// Whether no process has the id `pid`.
fn gone(pid: u32) -> bool {
    const ESRCH: i32 = 3;
    let Ok(pid) = alt_os::sys::pid_t::try_from(pid) else {
        return false;
    };
    pid > 0 && alt_os::sys::kill(pid, 0).is_err_and(|e| e.raw_os_error() == Some(ESRCH))
}

/// Removes the directories that commands cut short left in the tree to
/// ask in, by the notes in `own`, the directory of the workspace: each
/// is the directory its note names and one such a command made, with
/// the empty files it made in it. Nothing else is removed, and nothing
/// is looked for in the tree. A workspace no command of which was cut
/// short has no notes, and is asked for them alone.
pub(in crate::native) fn clear_left(own: &Path) -> Res<()> {
    let notes = notes(own);
    let listing = match std::fs::read_dir(&notes) {
        Ok(listing) => listing,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for note in listing {
        let note = note?;
        let name = note.file_name().into_encoded_bytes();
        let Some((owner, drawn)) = std::str::from_utf8(&name)
            .ok()
            .and_then(|name| name.split_once('-'))
        else {
            continue;
        };
        if !owner.parse().is_ok_and(gone) {
            continue;
        }
        let left = PathBuf::from(std::ffi::OsString::from_vec(std::fs::read(note.path())?));
        let named = format!("{AMONG}{drawn}");
        if left.file_name().is_some_and(|name| name == named.as_str()) {
            clear_one(&left)?;
        }
        std::fs::remove_file(note.path())?;
    }
    // a command that asks now may have put its note there
    let _ = std::fs::remove_dir(&notes);
    Ok(())
}

/// Removes the directory at `left`, which a command made to ask in,
/// with the empty files it made there.
fn clear_one(left: &Path) -> Res<()> {
    let listing = match std::fs::read_dir(left) {
        Ok(listing) => listing,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for entry in listing {
        let entry = entry?;
        if entry.metadata()?.len() == 0 && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    // it stays where anything but that is in it: that is nobody's to remove
    let _ = std::fs::remove_dir(left);
    Ok(())
}
