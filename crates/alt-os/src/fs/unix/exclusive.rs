//! The exclusive rename of a kernel or a file system that has none. The
//! name is taken first, which fails where anything has it: by an empty
//! directory for a directory, by a hard link for a file, or by an empty
//! file where the file system has no hard links. A rename then puts the
//! source in place of the empty directory or file; a hard link is left
//! as the name, and the source's own name removed.
//!
//! How the name is to be taken is noted in a claim beside the target,
//! `.<name>.alt-claim`, and kept on disk before it is taken. The one
//! renaming holds the claim locked from before it writes the note until
//! it has removed the claim again. The kernel releases the lock when its
//! holder ends, however it ends, and after a power cut nobody holds it: a
//! claim that the next one to rename to the name finds with a note in it
//! is what an interrupted rename left. That one removes from the name
//! only what the note tells of, and only where nothing is lost:
//!
//! - a hard link of the source, by device and inode, while the source
//!   keeps its own name;
//! - an empty directory or an empty file with no permission bits at all,
//!   which is how a placeholder is made, while the source keeps its own
//!   name, so that the rename did not happen; and, where the note got as
//!   far as the placeholder's device and inode, that very one.
//!
//! A thing at the name that no note tells of, an empty directory a user
//! made included, is never removed.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::lock::{self, Mode};
use crate::sys;

const MAGIC: &[u8] = b"alt-claim 1";
const SUFFIX: &[u8] = b".alt-claim";
/// the longest name of a directory entry on the systems alt runs on
const NAME_MAX: usize = 255;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Dir,
    File,
    Link,
}

/// How a rename takes the name.
struct Note {
    kind: Kind,
    /// the name taken, in its directory
    target: OsString,
    /// the source, as an absolute path
    source: PathBuf,
    /// the device and inode of what has the name once it is taken: the
    /// source's for a hard link, noted before it is made; a placeholder's,
    /// noted after it is made, which a power cut may keep from the disk
    made: Option<(u64, u64)>,
}

pub(super) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let is_dir = fs::symlink_metadata(from)?.is_dir();
    let name = to.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the target has no file name")
    })?;
    let parent = match to.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let path = parent.join(claim_name(name));
    let mut claim = hold(&path, parent)?;
    // where that fails the claim stays, and with it what it noted
    clear(&mut claim, name, to)?;
    let source = std::path::absolute(from)?;
    match renamed(&mut claim, &source, to, name, is_dir) {
        Ok(()) => {
            // a claim left here notes what the name no longer has, and
            // the next rename to it clears that note and nothing else
            let _ = fs::remove_file(&path);
            Ok(())
        }
        Err((error, false)) => {
            let _ = fs::remove_file(&path);
            Err(error)
        }
        Err((error, true)) => Err(error),
    }
}

/// Notes how the name is taken, takes it, and renames; on failure also
/// whether what took the name may still have it.
fn renamed(
    claim: &mut File,
    from: &Path,
    to: &Path,
    name: &OsStr,
    is_dir: bool,
) -> Result<(), (io::Error, bool)> {
    let mut note = Note {
        kind: if is_dir { Kind::Dir } else { Kind::Link },
        target: name.to_owned(),
        source: from.to_owned(),
        made: None,
    };
    take(claim, &mut note, from, to).map_err(|error| (error, false))?;
    let done = match note.kind {
        Kind::Dir | Kind::File => fs::rename(from, to),
        Kind::Link => fs::remove_file(from),
    };
    done.map_err(|error| (error, undo(to, &note).is_err()))
}

/// Takes the name as `note` says, after the note is on disk; a file
/// system without hard links has a file take it by a placeholder.
fn take(claim: &mut File, note: &mut Note, from: &Path, to: &Path) -> io::Result<()> {
    if note.kind == Kind::Link {
        let source = fs::symlink_metadata(from)?;
        note.made = Some((source.dev(), source.ino()));
        write_note(claim, note)?;
        match fs::hard_link(from, to) {
            Ok(()) => return Ok(()),
            // as Git does where it is told objects are made by rename: an
            // empty file made exclusively holds the name until the rename
            // replaces it
            Err(error) if without_links(&error) => {
                note.kind = Kind::File;
                note.made = None;
            }
            Err(error) => return Err(error),
        }
    }
    write_note(claim, note)?;
    let made = if note.kind == Kind::Dir {
        fs::DirBuilder::new().mode(0o0).create(to)?;
        fs::symlink_metadata(to)?
    } else {
        let made = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o0)
            .open(to)?;
        made.metadata()?
    };
    note.made = Some((made.dev(), made.ino()));
    // what the name was taken by, after its taking: cut short by a power
    // cut, the note still tells of the placeholder by what it is
    claim.write_all(&note.made_bytes())?;
    claim.sync_all()
}

/// Whether a hard link failed because the file system makes none.
fn without_links(error: &io::Error) -> bool {
    let code = error.raw_os_error();
    matches!(code, Some(sys::EPERM | sys::EMLINK | sys::ENOTSUP)) || code == Some(sys::EOPNOTSUPP)
}

/// Opens the claim at `path`, in `parent`, made where there is none,
/// and waits for its lock.
fn hold(path: &Path, parent: &Path) -> io::Result<File> {
    loop {
        let claim = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(sys::O_NOFOLLOW)
            .open(path)?;
        lock::acquire(&claim, Mode::Exclusive)?;
        // the one that held it last removes it, and a claim made since is
        // another file
        let held = claim.metadata()?;
        match fs::symlink_metadata(path) {
            Ok(found) if (found.dev(), found.ino()) == (held.dev(), held.ino()) => {
                // the claim's name goes to the disk before what it notes
                // is taken
                File::open(parent)?.sync_all()?;
                return Ok(claim);
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
}

/// Removes what the note in `claim` tells of, if anything, and empties it.
fn clear(claim: &mut File, name: &OsStr, to: &Path) -> io::Result<()> {
    let mut held = Vec::new();
    claim.read_to_end(&mut held)?;
    // a file of that name that no rename wrote, even cut short, is left
    // as it is
    let ours = held.is_empty() || held.starts_with(MAGIC) || MAGIC.starts_with(&held);
    if !ours {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "a file that is no claim has the name of the claim beside the target",
        ));
    }
    if let Some(note) = Note::parse(&held) {
        if note.target != name {
            return Err(io::Error::other(
                "the claim beside the target notes a rename to another name",
            ));
        }
        undo(to, &note)?;
    }
    claim.set_len(0)?;
    claim.rewind()
}

/// Removes from `to` what the note tells of, where `to` still has it and
/// it holds nothing that would be lost.
fn undo(to: &Path, note: &Note) -> io::Result<()> {
    let found = match fs::symlink_metadata(to) {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let at = (found.dev(), found.ino());
    let source = match fs::symlink_metadata(&note.source) {
        Ok(source) => (source.dev(), source.ino()),
        // the rename happened, or the source went: what has the name is
        // not what took it
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if note.made.is_some_and(|made| made != at) {
        return Ok(());
    }
    let placeholder = found.mode() & 0o7777 == 0;
    match note.kind {
        Kind::Link if note.made == Some(source) => fs::remove_file(to),
        // removing an empty directory is what tells it is empty
        Kind::Dir if placeholder && found.is_dir() => match fs::remove_dir(to) {
            Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            done => done,
        },
        Kind::File if placeholder && found.is_file() && found.len() == 0 => fs::remove_file(to),
        _ => Ok(()),
    }
}

/// Puts the note in the claim, in place of what it held, and has the disk
/// keep it before the name is taken.
fn write_note(claim: &mut File, note: &Note) -> io::Result<()> {
    claim.set_len(0)?;
    claim.rewind()?;
    claim.write_all(&note.bytes())?;
    claim.sync_all()
}

/// `.<name>.alt-claim`; where that is too long for a name, the part of
/// `name` that fits and a hash of all of it.
fn claim_name(name: &OsStr) -> OsString {
    let name = name.as_bytes();
    let mut claim = vec![b'.'];
    if 1 + name.len() + SUFFIX.len() <= NAME_MAX {
        claim.extend_from_slice(name);
    } else {
        // FNV-1a: one claim for each name, or for a few, which the note
        // tells apart
        let hash = name.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
        let hash = format!("-{hash:016x}");
        claim.extend_from_slice(&name[..NAME_MAX - 1 - hash.len() - SUFFIX.len()]);
        claim.extend_from_slice(hash.as_bytes());
    }
    claim.extend_from_slice(SUFFIX);
    OsString::from_vec(claim)
}

impl Note {
    /// `alt-claim 1`, the kind, the target name and the source, then the
    /// device and inode where they are known, each ended by a NUL, which
    /// no name holds: a field a power cut cuts short lacks its NUL and
    /// counts for nothing.
    fn bytes(&self) -> Vec<u8> {
        let kind: &[u8] = match self.kind {
            Kind::Dir => b"dir",
            Kind::File => b"file",
            Kind::Link => b"link",
        };
        let fields = [
            MAGIC,
            kind,
            self.target.as_bytes(),
            self.source.as_os_str().as_bytes(),
        ];
        let mut bytes = ended(&fields);
        bytes.extend(self.made_bytes());
        bytes
    }

    fn made_bytes(&self) -> Vec<u8> {
        match self.made {
            Some((dev, ino)) => ended(&[dev.to_string().as_bytes(), ino.to_string().as_bytes()]),
            None => Vec::new(),
        }
    }

    fn parse(bytes: &[u8]) -> Option<Note> {
        let mut fields: Vec<&[u8]> = bytes.split(|b| *b == 0).collect();
        // what follows the last NUL is a field cut short, or nothing
        fields.pop();
        let (&[magic, kind, target, source], made) = fields.split_first_chunk::<4>()?;
        if magic != MAGIC {
            return None;
        }
        let number = |field: &[u8]| std::str::from_utf8(field).ok()?.parse().ok();
        let made = match made {
            [dev, ino, ..] => Some((number(dev)?, number(ino)?)),
            _ => None,
        };
        let kind = match kind {
            b"dir" => Kind::Dir,
            b"file" => Kind::File,
            // a link is noted with the source's inode before it is made
            b"link" if made.is_some() => Kind::Link,
            _ => return None,
        };
        Some(Note {
            kind,
            target: OsStr::from_bytes(target).to_owned(),
            source: PathBuf::from(OsStr::from_bytes(source)),
            made,
        })
    }
}

/// The fields, each ended by a NUL.
fn ended(fields: &[&[u8]]) -> Vec<u8> {
    fields
        .iter()
        .flat_map(|field| [*field, &b"\0"[..]])
        .flatten()
        .copied()
        .collect()
}
