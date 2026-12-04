//! A note of what a command puts in a working tree for a moment, kept
//! in the directory the workspace keeps what is its own in: a file
//! named by sixteen digits drawn for it, on disk before what it tells of
//! is in the tree, and locked by the process that made it for as long as
//! it lives. What a process that is gone left is found by its note,
//! which nothing holds any longer.

use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use alt_os::sys;

/// A name for a note: sixteen digits of base sixteen, in lower case.
pub(super) fn draw() -> io::Result<String> {
    let mut bytes = [0u8; 8];
    alt_os::random::fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Whether `name` is one [`draw`] gives.
pub(super) fn drawn(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Makes the note `name` in the directory `notes` with `content`, and
/// holds it. The note is on disk before this returns. `made` is called
/// each time the note is made and not held yet.
pub(super) fn hold(
    notes: &Path,
    name: &str,
    content: &[u8],
    made: &dyn Fn(),
) -> io::Result<(PathBuf, File)> {
    loop {
        match std::fs::create_dir(notes) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let note = notes.join(name);
        let mut new = File::options();
        let held = match new.write(true).create_new(true).open(&note) {
            Ok(held) => held,
            // a command that settled its own took the empty directory away
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        made();
        while let Err(e) = sys::flock(&held, sys::LOCK_EX) {
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
        // whether the note is on disk, and is the one held: one that
        // settles what is left may have taken it for such before it was
        // held, and the directory of the notes with it
        let kept = || {
            io::Write::write_all(&mut &held, content)?;
            held.sync_all()?;
            match File::open(notes).and_then(|notes| notes.sync_all()) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
                synced => synced?,
            }
            let there = note.symlink_metadata().ok().map(|m| (m.dev(), m.ino()));
            let ours = held.metadata()?;
            Ok(there == Some((ours.dev(), ours.ino())))
        };
        match kept() {
            Ok(true) => return Ok((note, held)),
            // closed alone, it would stay held by a child made just now
            Ok(false) => drop(alt_os::lock::release(&held)),
            Err(e) => {
                let _ = alt_os::lock::release(&held);
                return Err(e);
            }
        }
    }
}

/// Lets go of the note at `note`, held through `held`, and takes it
/// away with the directory of the notes where no other is in it.
pub(super) fn done(note: &Path, held: &File, remove: bool) {
    // closed alone, the note would stay held by a child made just now
    let _ = alt_os::lock::release(held);
    if remove {
        let _ = std::fs::remove_file(note);
        // other notes may be there, of commands that are at it now
        let _ = note.parent().map(std::fs::remove_dir);
    }
}

/// Goes through the notes in `notes` that nothing holds: `settle` does
/// what each tells of, and the note goes where it could. Where it could
/// not, the note stays and what `settle` says of it is returned: each
/// time, or with `once` a single time for a note, which a file beside
/// it then tells of. Such a file whose note is gone goes too.
pub(super) fn settle_left(
    notes: &Path,
    once: bool,
    settle: &dyn Fn(&Path) -> Result<(), String>,
) -> Vec<String> {
    let mut told = Vec::new();
    let Ok(listing) = std::fs::read_dir(notes) else {
        return told;
    };
    for note in listing.flatten() {
        let note = note.path();
        let named = note.file_stem().and_then(|name| name.to_str());
        if !named.is_some_and(drawn) {
            continue;
        }
        if note.extension().is_some() {
            // told of a note that somebody has done with since
            if note.extension() == Some("told".as_ref()) && !note.with_extension("").exists() {
                let _ = std::fs::remove_file(&note);
            }
            continue;
        }
        let Ok(held) = File::open(&note) else {
            continue;
        };
        // held by the command that made it for as long as it lives
        if sys::flock(&held, sys::LOCK_EX | sys::LOCK_NB).is_err() {
            continue;
        }
        let said = note.with_extension("told");
        match settle(&note) {
            Ok(()) => {
                let _ = std::fs::remove_file(&note);
                let _ = std::fs::remove_file(&said);
            }
            Err(line) if !once || File::create_new(&said).is_ok() => told.push(line),
            Err(_) => {}
        }
        let _ = alt_os::lock::release(&held);
    }
    // a command that is at it now may have put its note there
    let _ = std::fs::remove_dir(notes);
    told
}
