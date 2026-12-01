//! A lock on an open file that is let go of where it is dropped.
//!
//! Closing the file lets go of its lock only once every copy of the
//! opening is closed, and a child that another thread is making at that
//! moment has a copy until it becomes another program: whoever tries the
//! lock in between finds it held by nobody that runs. Unlocking lets go
//! of it for every copy at once.

use std::fs::File;
use std::io;
use std::ops::Deref;

pub struct Lock(File);

impl Lock {
    /// `file`, whose lock, taken by whoever has it, goes when this does.
    pub fn of(file: File) -> Lock {
        Lock(file)
    }

    /// Takes the lock on `file` for this opening alone, and waits for it.
    pub fn wait(file: File) -> io::Result<Lock> {
        let lock = Lock(file);
        loop {
            match alt_os::sys::flock(&lock.0, alt_os::sys::LOCK_EX) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                taken => return taken.map(|()| lock),
            }
        }
    }

    /// [`wait`](Self::wait) without the wait: `None` where another
    /// opening holds the lock.
    pub fn try_now(file: File) -> io::Result<Option<Lock>> {
        let lock = Lock(file);
        match alt_os::sys::flock(&lock.0, alt_os::sys::LOCK_EX | alt_os::sys::LOCK_NB) {
            Ok(()) => Ok(Some(lock)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl Deref for Lock {
    type Target = File;

    fn deref(&self) -> &File {
        &self.0
    }
}

impl std::ops::DerefMut for Lock {
    fn deref_mut(&mut self) -> &mut File {
        &mut self.0
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = alt_os::lock::release(&self.0);
    }
}
