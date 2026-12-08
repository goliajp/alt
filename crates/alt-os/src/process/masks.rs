//! What becomes of a signal sent to a process: whether the process
//! discards it, whether it waits there, taken by none of its threads, and
//! what keeps it from being taken.

use crate::sys;

/// Whether the process `id` discards the signal `signal`: sent it, it
/// goes on as though it was not. One that catches it, or that it ends,
/// does not; nor one that has begun to end, or has ended, whatever it
/// did before; nor one that cannot be asked about.
pub fn ignores(id: u32, signal: sys::c_int) -> bool {
    has(os::ignored(id), signal)
}

/// Whether the signal `signal`, sent to the process `id` as a whole,
/// waits there, taken by none of its threads: each blocks it, or the
/// process is stopped, or it waits in the kernel where no signal reaches
/// it. Not where it cannot be asked about, nor on macOS, whose kernel
/// tells of no signal that waits.
pub fn pending(id: u32, signal: sys::c_int) -> bool {
    has(os::pending(id), signal)
}

/// Whether no thread of the process `id` can take the signal `signal`
/// sent to it as a whole until something else comes first: the process
/// waits in the kernel where no signal reaches it, or each of its threads
/// blocks the signal. Not where it cannot be asked about, nor on macOS.
pub fn held_off(id: u32, signal: sys::c_int) -> bool {
    os::waits_in_kernel(id)
        || os::blocked(id).is_some_and(|each| each.iter().all(|m| has(Some(*m), signal)))
}

/// Whether the process `id` is stopped by a signal, as SIGSTOP stops one:
/// it takes no other signal until it is continued. Linux tells that apart
/// from a stop by a process that traces it ([`trace_stopped`]); macOS
/// does not, and tells either.
pub fn stopped_by_signal(id: u32) -> bool {
    os::stopped_by_signal(id)
}

/// Whether the process `id` is stopped by a process that traces it: as a
/// debugger stops one at a breakpoint, for as long as it likes, and as
/// `strace` stops one at each system call, for a moment. A signal sent to
/// it waits until the tracer lets it go on. Never so on macOS, which
/// does not tell such a stop apart ([`stopped_by_signal`]).
pub fn trace_stopped(id: u32) -> bool {
    os::trace_stopped(id)
}

/// Whether `mask`, whose bit `n - 1` is the signal `n`, has `signal`.
fn has(mask: Option<u64>, signal: sys::c_int) -> bool {
    let Some(bit) = u32::try_from(signal - 1).ok().filter(|bit| *bit < 64) else {
        return false;
    };
    mask.is_some_and(|mask| mask & (1 << bit) != 0)
}

#[cfg(target_os = "linux")]
mod os {
    use std::path::Path;

    /// The mask on the line `name` of the status file `status`.
    fn mask_in(status: &Path, name: &str) -> Option<u64> {
        let status = std::fs::read_to_string(status).ok()?;
        let line = status.lines().find_map(|line| line.strip_prefix(name))?;
        u64::from_str_radix(line.trim(), 16).ok()
    }

    /// The mask on the line `name` of what the kernel tells of the
    /// process `id`.
    fn mask(id: u32, name: &str) -> Option<u64> {
        mask_in(Path::new(&format!("/proc/{id}/status")), name)
    }

    /// The state of the process `id` as the kernel tells it: the first
    /// field behind the name, which is in brackets and may hold any byte.
    fn state(id: u32) -> Option<u8> {
        let stat = std::fs::read(format!("/proc/{id}/stat")).ok()?;
        let behind = stat.iter().rposition(|byte| *byte == b')')?;
        stat.get(behind + 2).copied()
    }

    pub fn waits_in_kernel(id: u32) -> bool {
        state(id) == Some(b'D')
    }

    pub fn stopped_by_signal(id: u32) -> bool {
        state(id) == Some(b'T')
    }

    pub fn trace_stopped(id: u32) -> bool {
        state(id) == Some(b't')
    }

    /// The signals each thread of the process `id` blocks; none where a
    /// thread could not be asked about, as one that ended meanwhile.
    pub fn blocked(id: u32) -> Option<Vec<u64>> {
        let tasks = std::fs::read_dir(format!("/proc/{id}/task")).ok()?;
        let each = tasks.map(|task| mask_in(&task.ok()?.path().join("status"), "SigBlk:"));
        each.collect::<Option<Vec<u64>>>()
            .filter(|each| !each.is_empty())
    }

    pub fn ignored(id: u32) -> Option<u64> {
        mask(id, "SigIgn:")
    }

    /// the signals sent to the process as a whole, not to one thread
    pub fn pending(id: u32) -> Option<u64> {
        mask(id, "ShdPnd:")
    }
}

#[cfg(target_os = "macos")]
mod os {
    use crate::sys;

    /// What the kernel tells of the process `id` as `struct kinfo_proc`.
    fn info(id: u32) -> Option<[u8; sys::KINFO_PROC]> {
        let pid = sys::c_int::try_from(id).ok()?;
        let mut name = [sys::CTL_KERN, sys::KERN_PROC, sys::KERN_PROC_PID, pid];
        let mut info = [0u8; sys::KINFO_PROC];
        let mut size = sys::KINFO_PROC;
        // SAFETY: the name is as long as it is said to be, and the buffer
        // is as long as `size` says
        let rc = unsafe {
            sys::sysctl(
                name.as_mut_ptr(),
                name.len() as sys::c_uint,
                (&raw mut info).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        // none of that number leaves the buffer as it was
        (rc == 0 && size == sys::KINFO_PROC).then_some(info)
    }

    /// The `int` at `at` in `info`.
    fn int(info: &[u8; sys::KINFO_PROC], at: usize) -> Option<i32> {
        Some(i32::from_ne_bytes(info[at..at + 4].try_into().ok()?))
    }

    pub fn ignored(id: u32) -> Option<u64> {
        let info = info(id)?;
        // the mask of one that is ending says nothing of what it did
        if int(&info, sys::KINFO_PROC_FLAG)? & sys::P_WEXIT != 0 {
            return Some(0);
        }
        Some(u64::from(int(&info, sys::KINFO_PROC_SIGIGNORE)? as u32))
    }

    pub fn pending(_: u32) -> Option<u64> {
        None
    }

    pub fn waits_in_kernel(_: u32) -> bool {
        false
    }

    pub fn blocked(_: u32) -> Option<Vec<u64>> {
        None
    }

    /// the kernel has one state for a stop by a signal and by a tracer
    pub fn stopped_by_signal(id: u32) -> bool {
        crate::process::suspended(id)
    }

    pub fn trace_stopped(_: u32) -> bool {
        false
    }
}
