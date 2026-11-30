//! An open directory: what is in it, and the directories under it opened
//! by their names in it.
//!
//! A walk that opens each directory from the one above it resolves every
//! name once, whatever the length of the path down to it, and is not led
//! elsewhere by a directory that is swapped for a link while it walks.

use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::time::SystemTime;

#[cfg(windows)]
mod nt;
#[cfg(unix)]
#[path = "dir/unix.rs"]
mod os;
#[cfg(windows)]
#[path = "dir/windows.rs"]
mod os;

/// What an entry of a directory is, as the directory tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    /// A symbolic link, whatever it points to. On Windows every reparse
    /// point that stands for another name: a symbolic link, a junction, a
    /// mount point. A reparse point of another kind (a placeholder of a
    /// cloud or projected file system, a deduplicated file) is the
    /// directory or the file it is.
    Link,
    /// A FIFO, a socket or a device.
    Other,
}

/// What a file system keeps of an entry besides its name. Of a link it
/// is what is kept of the link itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    /// what the entry is. Linux and macOS: when this was asked, which
    /// may be after another thing took the name the listing told of.
    /// Windows: as the listing told it
    pub kind: Kind,
    /// the bytes a file holds
    pub size: u64,
    /// when the content last changed; `None`, as for the next, where the
    /// file system keeps no such time or tells one no instant stands for
    pub modified: Option<SystemTime>,
    /// when the entry itself last changed: its content, name or
    /// attributes
    pub changed: Option<SystemTime>,
    /// the number the file system knows the file by, one for all its
    /// names: the inode, on Windows the file identifier in 64 bits.
    /// `None` wherever [`crate::fs::identity`] is an error: on a file
    /// system that numbers no files (FAT, exFAT) and on a share of a
    /// Samba server. ReFS knows its files by longer numbers and tells
    /// 64 bits made of one, which Microsoft does not promise to differ
    /// for every two files
    pub file: Option<u64>,
    /// the number of the device the file is on (`st_dev`). `None` on
    /// Windows, where a listing does not tell it: every entry that is no
    /// [`Kind::Link`] is on the volume of the directory listed
    pub device: Option<u64>,
    /// the permission bits (`st_mode` without the kind of file: the
    /// nine of owner, group and others and the three above them).
    /// `None` on Windows, which keeps none: who may do what is told by
    /// a list of its own, and nothing marks a file as a program
    pub permissions: Option<u32>,
}

/// An entry of a directory, for as long as the call it is given to runs.
pub struct Entry<'a> {
    name: &'a OsStr,
    kind: Kind,
    more: os::More<'a>,
}

impl Entry<'_> {
    /// The name, which is never `.` or `..`. Its bytes are those
    /// [`crate::path::bytes`] gives.
    pub fn name(&self) -> &OsStr {
        self.name
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// What the file system keeps of the entry.
    ///
    /// Windows: what the directory holds of it, which came with the
    /// listing and costs nothing. NTFS brings that up to date when a
    /// handle of the file is closed and for the name the handle was
    /// opened by: while a file is being written, and under the other
    /// names of a file that has several, it may be what the file was.
    /// Linux and macOS: the file system is asked when this is called,
    /// and an entry that is gone since it was listed is an error of the
    /// kind `NotFound`.
    pub fn stat(&self) -> io::Result<Stat> {
        self.more.stat()
    }
}

/// An open directory.
#[derive(Debug)]
pub struct Dir(os::Dir);

impl Dir {
    /// Opens the directory at `path`; a link on the way to it, or in its
    /// place, is followed.
    pub fn open(path: &Path) -> io::Result<Dir> {
        os::Dir::open(path).map(Dir)
    }

    /// The directory `name` in this one; `None` when there is no such
    /// directory: when nothing has the name, or what has it is a file or
    /// a link, which is not followed. What [`Dir::each`] tells to be a
    /// [`Kind::Dir`] is opened, or the call is an error. A name that is
    /// more than one name, `.` or `..` is an error of the kind
    /// `InvalidInput`, and so on Windows is one with a colon in it, which
    /// no entry has: what follows a colon names a stream of the entry
    /// before it, and `sub::$INDEX_ALLOCATION` is the directory `sub`.
    pub fn open_child(&self, name: &OsStr) -> io::Result<Option<Dir>> {
        let bytes = name.as_encoded_bytes();
        let apart: &[u8] = if cfg!(windows) { b"/\\:" } else { b"/" };
        let more = bytes.iter().any(|byte| apart.contains(byte));
        if more || matches!(bytes, b"" | b"." | b"..") {
            let one = "not one name of a directory";
            return Err(io::Error::new(io::ErrorKind::InvalidInput, one));
        }
        Ok(self.0.open_child(name)?.map(Dir))
    }

    /// Calls `each` with every entry of the directory, in the order the
    /// file system holds them, which is none in particular. Every call
    /// begins with the first.
    pub fn each(&self, mut each: impl FnMut(Entry<'_>)) -> io::Result<()> {
        self.0
            .each(&mut |name, kind, more| each(Entry { name, kind, more }))
    }
}
