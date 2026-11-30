//! Advisory locks on open files.
//!
//! A lock is held by one opening of a file and keeps out the other
//! openings that ask for a lock that does not go with it, in this process
//! or another. It keeps nobody from reading or writing the file. A copy
//! made of the opening (`try_clone`) holds the same lock: released through
//! either, it is released. Closing the last handle of the opening, or the
//! end of the process, releases it.
//!
//! Linux and macOS: `flock`. Windows: `LockFileEx` on one byte far beyond
//! where any file ends. A lock of Windows keeps other handles from
//! reading and writing the bytes it covers, and covering no byte of the
//! file is what makes this one advisory there too.
//!
//! What is locked is a file, opened the way the standard library opens
//! one. The systems differ in what else they take, and none of it is to
//! be relied on:
//!
//! - a directory is locked by `flock` and refused by Windows
//!   (`ERROR_INVALID_PARAMETER`)
//! - Windows asks that the opening may read or write the file; `flock`
//!   asks nothing of it
//! - a handle of Windows opened for overlapped use is not to be given:
//!   a call that has to wait returns at once on it, with an error and
//!   without the lock, and the system goes on using what the call has
//!   since let go of
//!
//! An opening that asks again for the lock it holds, in the same mode or
//! the other, is not sure to hold it throughout: Windows has it released
//! first, `flock` changes a mode by releasing first and leaves a lock
//! asked for again in its mode alone. A caller that must not let another
//! in asks once.
//!
//! While a thread waits in [`acquire`], Windows makes every other call on
//! the same opening wait for it, a read and a [`release`] too, through
//! this handle or a copy of it; `flock` holds up nobody but the caller.
//! Threads that share a lock file open it each for itself. On Windows the
//! wait is not broken off by anything short of the lock or the end of the
//! process; on Linux and macOS a signal breaks it off, with an error of
//! the kind `Interrupted`.
//!
//! After a process ends without releasing, its lock is gone when the
//! system has closed its handles, which on Windows may be a moment after
//! the process is seen to have ended.
//!
//! The lock the standard library takes (`File::lock`) is this very lock
//! on Linux and macOS. On Windows it covers every byte a file can have:
//! it and this one keep each other out, and while it is held no other
//! handle reads or writes the file.

use std::fs::File;
use std::io;

/// What a lock lets the other openings of the file hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// others may hold it shared as well
    Shared,
    /// no other holds any
    Exclusive,
}

/// Takes the lock on `file` in `mode`, waiting for as long as another
/// opening holds one that does not go with it. An opening that holds the
/// lock already has it in `mode` afterwards, and may have been without
/// it in between. After an error the opening may hold no lock.
pub fn acquire(file: &File, mode: Mode) -> io::Result<()> {
    os::lock(file, mode, true).map(|_| ())
}

/// [`acquire`] without the wait: `false` where another opening holds a
/// lock that does not go with `mode`. An opening that held the lock, in
/// this mode or the other, and is answered `false` holds it no more.
pub fn try_acquire(file: &File, mode: Mode) -> io::Result<bool> {
    os::lock(file, mode, false)
}

/// Releases the lock `file` holds; nothing where it holds none.
pub fn release(file: &File) -> io::Result<()> {
    os::unlock(file)
}

#[cfg(unix)]
mod os {
    use super::Mode;
    use crate::sys;
    use std::fs::File;
    use std::io;

    pub fn lock(file: &File, mode: Mode, wait: bool) -> io::Result<bool> {
        let mode = match mode {
            Mode::Shared => sys::LOCK_SH,
            Mode::Exclusive => sys::LOCK_EX,
        };
        let flags = if wait { mode } else { mode | sys::LOCK_NB };
        match sys::flock(file, flags) {
            Ok(()) => Ok(true),
            // some of these systems leave the opening the lock it had in
            // another mode, and some take it away
            Err(error) if !wait && error.kind() == io::ErrorKind::WouldBlock => {
                unlock(file).map(|()| false)
            }
            Err(error) => Err(error),
        }
    }

    pub fn unlock(file: &File) -> io::Result<()> {
        sys::flock(file, sys::LOCK_UN)
    }
}

#[cfg(windows)]
mod os {
    use super::Mode;
    use crate::win;
    use std::fs::File;
    use std::io;
    use std::os::windows::io::AsRawHandle;

    const LOCKFILE_FAIL_IMMEDIATELY: u32 = 1;
    const LOCKFILE_EXCLUSIVE_LOCK: u32 = 2;

    /// The one byte that is locked: the last a file offset can name.
    fn place() -> win::OVERLAPPED {
        const AT: u64 = i64::MAX as u64;
        win::OVERLAPPED {
            Internal: 0,
            InternalHigh: 0,
            Offset: AT as u32,
            OffsetHigh: (AT >> 32) as u32,
            hEvent: std::ptr::null_mut(),
        }
    }

    pub fn lock(file: &File, mode: Mode, wait: bool) -> io::Result<bool> {
        // a handle that asks again is refused an exclusive lock it holds
        // itself and holds a shared one twice over
        unlock(file)?;
        let mut flags = 0;
        if mode == Mode::Exclusive {
            flags |= LOCKFILE_EXCLUSIVE_LOCK;
        }
        if !wait {
            flags |= LOCKFILE_FAIL_IMMEDIATELY;
        }
        // SAFETY: the handle is open for the duration of the borrow, and
        // the place outlives the call, which a handle opened for
        // synchronous use does not return from before it is done
        let taken = unsafe { win::LockFileEx(file.as_raw_handle(), flags, 0, 1, 0, &mut place()) };
        match win::checked(taken) {
            Ok(()) => Ok(true),
            Err(error) if !wait && error.raw_os_error() == Some(win::ERROR_LOCK_VIOLATION) => {
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    pub fn unlock(file: &File) -> io::Result<()> {
        // SAFETY: as for the lock
        let released = unsafe { win::UnlockFileEx(file.as_raw_handle(), 0, 1, 0, &mut place()) };
        match win::checked(released) {
            Err(error) if error.raw_os_error() != Some(win::ERROR_NOT_LOCKED) => Err(error),
            _ => Ok(()),
        }
    }
}
