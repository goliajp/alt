//! Other processes of the machine, by their numbers: whether one runs,
//! and ending it.
//!
//! A number is the one `std::process::id` and `Child::id` give. It names
//! a process only for as long as that process is there; once it is gone
//! the system gives its number to another.

use std::io;

/// Whether a process has the number `id`. One that has ended and that
/// its parent has not asked about yet counts as there on Linux and macOS;
/// on Windows a process that has ended is not there, whoever still holds
/// a handle of it.
pub fn alive(id: u32) -> bool {
    os::alive(id)
}

/// Asks the process `id` to end; `false` where there is none.
///
/// Linux and macOS send `SIGTERM`, which a process may take to finish
/// what it does and which it may ignore. Windows has nothing of the
/// kind: the process is ended as by [`kill`], and one that is to end in
/// its own time has to be asked over a channel of its own first.
pub fn terminate(id: u32) -> io::Result<bool> {
    os::end(id, false)
}

/// Ends the process `id` without a word to it; `false` where there is
/// none. Nothing of the process runs any more: what it was writing stays
/// as far as it got.
pub fn kill(id: u32) -> io::Result<bool> {
    os::end(id, true)
}

#[cfg(unix)]
mod os {
    use crate::sys;
    use std::io;

    const ESRCH: i32 = 3;

    fn signalled(id: u32, signal: sys::c_int) -> io::Result<bool> {
        // zero and what is negative as a pid name groups of processes
        let id = sys::pid_t::try_from(id).ok().filter(|id| *id > 0);
        let Some(id) = id else {
            return Ok(false);
        };
        match sys::kill(id, signal) {
            Ok(()) => Ok(true),
            Err(error) if error.raw_os_error() == Some(ESRCH) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub fn alive(id: u32) -> bool {
        // a process of another user is there and may not be signalled
        signalled(id, 0).unwrap_or(true)
    }

    pub fn end(id: u32, at_once: bool) -> io::Result<bool> {
        signalled(id, if at_once { sys::SIGKILL } else { sys::SIGTERM })
    }
}

#[cfg(windows)]
mod os {
    use crate::win;
    use std::io;
    use std::os::windows::io::AsRawHandle;

    const PROCESS_TERMINATE: u32 = 0x1;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const WAIT_TIMEOUT: u32 = 258;

    /// The process `id` opened for `access`; `None` where there is none.
    fn open(id: u32, access: u32) -> io::Result<Option<std::os::windows::io::OwnedHandle>> {
        // SAFETY: the call takes no pointers
        let handle = unsafe { win::OpenProcess(access | win::SYNCHRONIZE, 0, id) };
        match win::owned(handle) {
            Ok(handle) => Ok(Some(handle)),
            // the answer for a number no process has
            Err(error) if error.raw_os_error() == Some(win::ERROR_INVALID_PARAMETER) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Whether the process behind `handle` has not ended: a handle keeps
    /// the number of an ended process from being given to another.
    fn running(handle: &impl AsRawHandle) -> bool {
        // SAFETY: the handle is open and was opened to be waited on
        unsafe { win::WaitForSingleObject(handle.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }

    pub fn alive(id: u32) -> bool {
        match open(id, PROCESS_QUERY_LIMITED_INFORMATION) {
            Ok(Some(handle)) => running(&handle),
            Ok(None) => false,
            // a process of another user is there and may not be opened
            Err(_) => true,
        }
    }

    pub fn end(id: u32, _at_once: bool) -> io::Result<bool> {
        let Some(handle) = open(id, PROCESS_TERMINATE)? else {
            return Ok(false);
        };
        if !running(&handle) {
            return Ok(false);
        }
        // SAFETY: the handle is open and was opened to end the process
        match win::checked(unsafe { win::TerminateProcess(handle.as_raw_handle(), 1) }) {
            // the answer for a process that ended between the question
            // and the call
            Err(_) if !running(&handle) => Ok(false),
            done => done.map(|()| true),
        }
    }
}
