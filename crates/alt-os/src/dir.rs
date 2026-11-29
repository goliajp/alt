//! An open directory: what is in it, and the directories under it opened
//! by their names in it.
//!
//! A walk that opens each directory from the one above it resolves every
//! name once, whatever the length of the path down to it, and is not led
//! elsewhere by a directory that is swapped for a link while it walks.

use std::ffi::OsStr;
use std::io;
use std::path::Path;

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

/// An entry of a directory, for as long as the call it is given to runs.
pub struct Entry<'a> {
    name: &'a OsStr,
    kind: Kind,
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
    /// `InvalidInput`.
    pub fn open_child(&self, name: &OsStr) -> io::Result<Option<Dir>> {
        let bytes = name.as_encoded_bytes();
        let more = bytes.contains(&b'/') || cfg!(windows) && bytes.contains(&b'\\');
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
        self.0.each(&mut |name, kind| each(Entry { name, kind }))
    }
}
