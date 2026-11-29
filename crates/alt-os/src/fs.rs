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
///   rename, in a step of its own that others may see
/// - nothing is known of what a power cut in the middle of it leaves:
///   FAT and exFAT keep no journal
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    os::replace(from, to)
}

/// Renames `from` to `to` and fails with `AlreadyExists` if `to` exists,
/// leaving both as they were.
pub fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    os::rename_exclusive(from, to)
}

/// Asks the file system to bring what `directory` holds of names to the
/// disk. What the names are worth after a power cut that comes after the
/// call returned differs by system:
///
/// - Linux and macOS: `fsync` of the directory, on macOS with the drive
///   made to write out its cache. A file made in the directory, renamed
///   in it or removed from it before the call is so afterwards.
/// - Windows: `FlushFileBuffers` on a handle of the directory opened for
///   writing, which the caller must be allowed to open. The request is
///   one the file systems of Windows take for a directory, and nothing
///   Microsoft publishes says the names in the directory are written by
///   it. NTFS journals every change of a name, which keeps a volume
///   whole and is no word on when a change is on the disk. FAT writes
///   nothing of a directory that is not the root of its volume and has
///   the drive write out its cache. A network share refuses the request
///   (`ERROR_INVALID_FUNCTION`), which is the error returned.
///
/// So on Windows a name that has to outlast a power cut is not made to
/// by this call alone: the file of that name is flushed as well
/// (`File::sync_all`), which FAT answers by writing the entry of the
/// file in its directory.
pub fn sync_dir(directory: &Path) -> io::Result<()> {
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
/// which NTFS and ReFS have and a network share hands on; on a file
/// system that numbers no files (FAT, exFAT) an error of the kind
/// `InvalidInput`.
pub fn identity(file: &File) -> io::Result<Identity> {
    let (volume, file) = os::identity(file)?;
    Ok(Identity { volume, file })
}

/// The bytes the caller may still write on the disk `directory` is on.
pub fn available(directory: &Path) -> io::Result<u64> {
    os::available(directory)
}
