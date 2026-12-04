//! Other processes of the machine, by their numbers: whether one runs or
//! has ended, and ending it.
//!
//! A number is the one `std::process::id` and `Child::id` give. It names
//! a process only for as long as that process is there; once it is gone
//! the system gives its number to another.

use std::io;

#[cfg(unix)]
mod exit;
#[cfg(unix)]
mod masks;
#[cfg(unix)]
pub use exit::Exit;
#[cfg(unix)]
pub use masks::{held_off, ignores, pending, stopped_by_signal, trace_stopped};

/// Whether a process has the number `id`. One that has ended and that
/// its parent has not asked about yet counts as there on Linux and macOS;
/// on Windows a process that has ended is not there, whoever still holds
/// a handle of it.
pub fn alive(id: u32) -> bool {
    os::alive(id)
}

/// Whether the process `id` runs no more: none has the number, or the
/// one that has it has ended and is only still there for its parent to
/// ask what became of it. On Linux and macOS such a one counts as there
/// for [`alive`] and can be sent a signal like any other, and nothing of
/// it runs; on Windows it is the one [`alive`] says is not there. A
/// process that cannot be asked about is taken to run.
pub fn ended(id: u32) -> bool {
    over::ended(id)
}

/// Whether the process `id` is stopped, by a signal or by a process that
/// traces it: nothing of it runs, and no signal but the one that
/// continues it is taken, until it is continued, or let go by the one
/// that traces it. Nowhere so on Windows, which has no such state.
pub fn suspended(id: u32) -> bool {
    over::suspended(id)
}

/// The processor time the process `id` has spent so far, in user and in
/// system mode together, without that of its children; `None` where it
/// cannot be asked about, as for one of another user on macOS, or one
/// that is gone. One that has ended and waits for its parent still tells.
pub fn cpu_time(id: u32) -> Option<std::time::Duration> {
    over::cpu_time(id)
}

/// Has the program `command` runs keep `fd` open: it is closed in that
/// program otherwise, as every descriptor of this process is that it
/// opened. The descriptor stays closed on `exec` in this process, so
/// that no other program started from here holds it.
#[cfg(unix)]
pub fn hand_down(command: &mut std::process::Command, fd: std::os::fd::RawFd) {
    use std::os::unix::process::CommandExt;
    let kept = move || {
        // SAFETY: fcntl takes no pointers and may be called between
        // fork and exec
        match unsafe { crate::sys::fcntl(fd, crate::sys::F_SETFD, 0) } {
            -1 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    };
    // SAFETY: the closure only calls fcntl, which is safe after fork
    unsafe { command.pre_exec(kept) };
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

#[cfg(target_os = "linux")]
mod over {
    pub fn ended(id: u32) -> bool {
        let stat = match std::fs::read(format!("/proc/{id}/stat")) {
            Ok(stat) => stat,
            Err(error) => return error.kind() == std::io::ErrorKind::NotFound,
        };
        // the state is the first field behind the name, which is in
        // brackets and may hold any byte
        let behind = stat.iter().rposition(|byte| *byte == b')');
        let state = behind.and_then(|at| stat.get(at + 2));
        matches!(state, Some(b'Z' | b'X'))
    }

    /// `T` for one stopped by a signal, `t` for one stopped by a tracer
    pub fn suspended(id: u32) -> bool {
        let stat = std::fs::read(format!("/proc/{id}/stat")).unwrap_or_default();
        let behind = stat.iter().rposition(|byte| *byte == b')');
        matches!(behind.and_then(|at| stat.get(at + 2)), Some(b'T' | b't'))
    }

    unsafe extern "C" {
        safe fn sysconf(name: crate::sys::c_int) -> crate::sys::c_long;
    }

    /// The `sysconf` name of the ticks a second the times of a process
    /// are counted in.
    const SC_CLK_TCK: crate::sys::c_int = 2;

    pub fn cpu_time(id: u32) -> Option<std::time::Duration> {
        let stat = std::fs::read(format!("/proc/{id}/stat")).ok()?;
        let behind = stat.iter().rposition(|byte| *byte == b')')?;
        let fields = std::str::from_utf8(&stat[behind + 1..]).ok()?;
        // the state is the third field, the user and system times the
        // fourteenth and fifteenth
        let mut fields = fields.split_ascii_whitespace().skip(11);
        let user: u64 = fields.next()?.parse().ok()?;
        let system: u64 = fields.next()?.parse().ok()?;
        let second = u64::try_from(sysconf(SC_CLK_TCK)).ok().filter(|t| *t > 0)?;
        let ticks = user + system;
        let nanos = u128::from(ticks % second) * 1_000_000_000 / u128::from(second);
        Some(std::time::Duration::new(ticks / second, nanos as u32))
    }
}

#[cfg(target_os = "macos")]
mod over {
    use crate::sys;

    /// the size of `struct proc_bsdinfo`, whose second field is the state
    const BSDINFO: usize = 136;
    const ESRCH: i32 = 3;

    /// The state of the process `id`, or why it could not be asked.
    fn state(id: u32) -> Result<u32, Option<i32>> {
        let id = sys::c_int::try_from(id).map_err(|_| Some(ESRCH))?;
        let mut info = [0u32; BSDINFO / 4];
        // SAFETY: the buffer is as long as it is said to be
        let filled = unsafe {
            sys::proc_pidinfo(
                id,
                sys::PROC_PIDTBSDINFO,
                0,
                (&raw mut info).cast(),
                BSDINFO as sys::c_int,
            )
        };
        match filled {
            filled if filled > 0 => Ok(info[1]),
            _ => Err(std::io::Error::last_os_error().raw_os_error()),
        }
    }

    pub fn ended(id: u32) -> bool {
        match state(id) {
            Ok(state) => state == sys::SZOMB,
            Err(why) => why == Some(ESRCH),
        }
    }

    pub fn suspended(id: u32) -> bool {
        state(id) == Ok(sys::SSTOP)
    }

    pub fn cpu_time(id: u32) -> Option<std::time::Duration> {
        let id = sys::c_int::try_from(id).ok()?;
        let mut usage = sys::rusage_info_v0::default();
        // SAFETY: the buffer is the struct of the flavor asked for
        let rc = unsafe { sys::proc_pid_rusage(id, sys::RUSAGE_INFO_V0, &raw mut usage) };
        if rc != 0 {
            return None;
        }
        let mut base = sys::mach_timebase_info_data_t::default();
        // SAFETY: the struct is the one the call fills
        if unsafe { sys::mach_timebase_info(&raw mut base) } != 0 || base.denom == 0 {
            return None;
        }
        let units = u128::from(usage.ri_user_time) + u128::from(usage.ri_system_time);
        let nanos = units * u128::from(base.numer) / u128::from(base.denom);
        Some(std::time::Duration::from_nanos(
            u64::try_from(nanos).unwrap_or(u64::MAX),
        ))
    }
}

#[cfg(windows)]
mod over {
    pub fn ended(id: u32) -> bool {
        !super::os::alive(id)
    }

    pub fn suspended(_: u32) -> bool {
        false
    }

    pub fn cpu_time(_: u32) -> Option<std::time::Duration> {
        None
    }
}
