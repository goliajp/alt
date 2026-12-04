//! What a store asks of a file system beyond reading and writing: a file
//! renamed over another or to a name nothing has, a directory flushed to
//! the disk, which file an open file is, and how much room a disk has
//! left.

use std::fs::File;
use std::io;
use std::path::Path;

#[cfg(unix)]
#[path = "fs/unix.rs"]
mod os;
#[cfg(windows)]
#[path = "fs/windows.rs"]
mod os;

/// Has the name `to` name the file `from` names, and `from` name nothing,
/// in one step: whoever opens `to` gets the file that was there before or
/// this one, never none and never a part of one. A file that was at `to`
/// is gone from its name and lives on for those who have it open, who
/// keep reading what it held.
///
/// Both names are on one file system. On Windows the file that was at
/// `to` may be open, mapped or read-only; where a program opened it and
/// did not let others delete it, the error is a sharing violation (32)
/// and nothing changed.
///
/// That is the rename of NTFS. A file system of Windows that has no such
/// rename (FAT, exFAT, a network share, also one of an NTFS volume) is
/// asked for the one it has, which differs in three ways:
///
/// - while any handle has `to` open, in this process too, it fails with
///   an access error (5) and nothing changed
/// - a read-only `to` has its read-only attribute taken off before the
///   rename, in a step of its own that others may see, and put back
///   where the rename fails all the same. Where that fails too the error
///   holds both failures, as an [`Unrestored`]
/// - nothing is known of what a power cut in the middle of it leaves:
///   FAT and exFAT keep no journal
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    os::replace(from, to)
}

/// A rename that failed, after which the read-only attribute that was
/// taken off its target for it could not be put back: the target is as it
/// was but for being writable. It is what [`io::Error::get_ref`] gives of
/// the error [`replace`] returns then, which is of the kind of the rename's
/// failure and has no code of the system of its own.
#[derive(Debug)]
pub struct Unrestored {
    /// why the rename failed
    pub renamed: io::Error,
    /// why the attribute was not put back
    pub restored: io::Error,
}

impl std::fmt::Display for Unrestored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Unrestored { renamed, restored } = self;
        write!(
            f,
            "{renamed}; and the file to be replaced was left writable: {restored}"
        )
    }
}

impl std::error::Error for Unrestored {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.renamed)
    }
}

impl Unrestored {
    /// The error of a rename that failed with `renamed`, after which
    /// putting the attribute back ended as `restored` tells.
    #[cfg(any(windows, test))]
    fn after(renamed: io::Error, restored: io::Result<()>) -> io::Error {
        match restored {
            Ok(()) => renamed,
            Err(restored) => io::Error::new(renamed.kind(), Unrestored { renamed, restored }),
        }
    }
}

/// Renames `from` to `to` and fails with `AlreadyExists` if `to` exists,
/// leaving both as they were.
///
/// Where the kernel or the file system has no such rename (Linux before
/// 3.15, NFS, a FUSE file system without it, a filter of system calls
/// that refuses it), the name is taken first, by an empty directory, a
/// hard link or an empty file, and the rename follows. While it runs a
/// claim, `.<name>.alt-claim`, lies beside `to`; what a rename that was
/// interrupted left at the name is cleared by the next rename to it.
pub fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    os::rename_exclusive(from, to)
}

/// What a file system made of a request to flush a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flushed {
    /// it took the request and reported no error
    Done,
    /// it has no such operation for a directory: nothing was flushed and
    /// nothing failed, and asking again will be answered the same
    Unsupported,
}

/// Asks the file system to bring what `directory` holds of names to the
/// disk.
///
/// A file system that answers that it has no such operation is no error
/// but [`Flushed::Unsupported`], on every system: the names in such a
/// directory are as durable as that file system makes them, which no
/// caller can better, and a caller that has written and flushed its files
/// goes on. The answers taken for that are `EINVAL` and `ENOTSUP` on
/// Linux and macOS. On Windows they are `ERROR_INVALID_FUNCTION`, which a
/// network share gives, and the two other codes a file system has for
/// what it does not have, `ERROR_NOT_SUPPORTED` and
/// `ERROR_INVALID_PARAMETER`. Every other failure is an error, among them
/// a directory that is not there or may not be opened and an error of
/// the disk.
///
/// What [`Flushed::Done`] says of the names after a power cut that comes
/// after the call returned differs by system:
///
/// - Linux: `fsync` of the directory. A file made in the directory,
///   renamed in it or removed from it before the call is so afterwards.
/// - macOS: the same, and the drive is made to write out its cache
///   (`F_FULLFSYNC`). A file system that cannot ask that of its drive, as
///   a network share cannot, is asked for `fsync` alone.
/// - Windows: `FlushFileBuffers` on a handle of the directory opened for
///   writing, which the caller must be allowed to open. The request is
///   one the file systems of Windows take for a directory, and nothing
///   Microsoft publishes says the names in the directory are written by
///   it. NTFS journals every change of a name, which keeps a volume
///   whole and is no word on when a change is on the disk. FAT writes
///   nothing of a directory that is not the root of its volume and has
///   the drive write out its cache.
///
/// So on Windows a name that has to outlast a power cut is not made to
/// by this call alone. For a file made or renamed, the file of that name
/// is flushed as well (`File::sync_all`) after it has the name: FAT
/// answers that by writing the entry of the file in its directory, as
/// its published source shows; that NTFS writes its journal up to the
/// rename by it is how NTFS is understood to work and is written
/// nowhere by Microsoft. For a file removed there is nothing to flush,
/// and no way to have the removal outlast a power cut is known.
pub fn sync_dir(directory: &Path) -> io::Result<Flushed> {
    os::sync_dir(directory)
}

/// Which file an open file is: equal for two openings of one file, by
/// whatever names they were opened, and for no two files that exist at
/// one time on one machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Identity {
    volume: u64,
    file: u128,
}

/// The identity of `file`. Linux and macOS: its device and inode.
/// Windows: the serial number of its volume and its file identifier,
/// which NTFS and ReFS have and a share of a Windows server hands on.
/// Where the system has no such answer the call is an error of the kind
/// `InvalidInput`: on a file system that numbers no files (FAT, exFAT),
/// and on a share of a Samba server, which numbers its files and tells
/// no volume apart from another.
pub fn identity(file: &File) -> io::Result<Identity> {
    let (volume, file) = os::identity(file)?;
    Ok(Identity { volume, file })
}

/// The bytes the caller may still write on the disk `directory` is on.
pub fn available(directory: &Path) -> io::Result<u64> {
    os::available(directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_that_failed_keeps_its_error_and_that_of_what_was_not_put_back() {
        let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
        let gone = || io::Error::from(io::ErrorKind::NotFound);
        let alone = Unrestored::after(denied(), Ok(()));
        assert_eq!(alone.kind(), io::ErrorKind::PermissionDenied);
        assert!(alone.get_ref().is_none());
        let both = Unrestored::after(denied(), Err(gone()));
        assert_eq!(both.kind(), io::ErrorKind::PermissionDenied);
        let held = both
            .get_ref()
            .unwrap()
            .downcast_ref::<Unrestored>()
            .unwrap();
        assert_eq!(held.renamed.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(held.restored.kind(), io::ErrorKind::NotFound);
        let said = both.to_string();
        assert!(said.contains(&denied().to_string()), "{said}");
        assert!(said.contains(&gone().to_string()), "{said}");
    }
}
