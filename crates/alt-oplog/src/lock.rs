//! Advisory locks on the log file.

use std::fs::File;

use crate::v1::OpLog;

impl OpLog {
    /// Runs `run` with the exclusive lock on the log taken. The lock is
    /// given up when `run` is over, also by a panic: what `run` calls may
    /// be the caller's, and the handle may live on in a process that goes
    /// on after it.
    pub(crate) fn locked<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> std::io::Result<T> {
        struct Locked<'a>(&'a mut OpLog);
        impl Drop for Locked<'_> {
            fn drop(&mut self) {
                // the lock is also dropped if the fd closes
                let _ = self.0.file.file().and_then(|file| unlock(&file));
            }
        }
        lock_exclusive(&*self.file.file()?)?;
        let locked = Locked(self);
        Ok(run(&mut *locked.0))
    }
}

/// Takes an exclusive advisory lock on the log file for the duration of one
/// append. The lock is that of the open file and is released when its last
/// handle closes, also by a crash, so there are no stale lock files.
pub(crate) fn lock_exclusive(file: &File) -> std::io::Result<()> {
    alt_os::lock::acquire(file, alt_os::lock::Mode::Exclusive)
}

pub(crate) fn lock_shared(file: &File) -> std::io::Result<()> {
    alt_os::lock::acquire(file, alt_os::lock::Mode::Shared)
}

pub(crate) fn unlock(file: &File) -> std::io::Result<()> {
    alt_os::lock::release(file)
}
