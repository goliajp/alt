//! What becomes of a signal sent to a process: whether the process
//! discards it or catches it, and whether it waits there, taken by none of its threads.

use crate::sys;

/// Whether the process `id` discards the signal `signal`: sent it, it
/// goes on as though it was not. One that catches it, or that it ends,
/// does not; nor one that has begun to end, or has ended, whatever it
/// did before; nor one that cannot be asked about.
pub fn ignores(id: u32, signal: sys::c_int) -> bool {
    has(os::ignored(id), signal)
}

/// Whether the process `id` catches the signal `signal`: sent it, a
/// function of its own runs. Not where it cannot be asked about.
pub fn catches(id: u32, signal: sys::c_int) -> bool {
    has(os::caught(id), signal)
}

/// Whether the signal `signal`, sent to the process `id` as a whole,
/// waits there, taken by none of its threads: each blocks it, or the
/// process is stopped, or it waits in the kernel where no signal reaches
/// it. Not where it cannot be asked about, nor on macOS, whose kernel
/// tells of no signal that waits.
pub fn pending(id: u32, signal: sys::c_int) -> bool {
    has(os::pending(id), signal)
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
    /// The mask on the line `name` of what the kernel tells of the
    /// process `id`.
    fn mask(id: u32, name: &str) -> Option<u64> {
        let status = std::fs::read_to_string(format!("/proc/{id}/status")).ok()?;
        let line = status.lines().find_map(|line| line.strip_prefix(name))?;
        u64::from_str_radix(line.trim(), 16).ok()
    }

    pub fn ignored(id: u32) -> Option<u64> {
        mask(id, "SigIgn:")
    }

    pub fn caught(id: u32) -> Option<u64> {
        mask(id, "SigCgt:")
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

    pub fn caught(id: u32) -> Option<u64> {
        let info = info(id)?;
        Some(u64::from(int(&info, sys::KINFO_PROC_SIGCATCH)? as u32))
    }

    pub fn pending(_: u32) -> Option<u64> {
        None
    }
}
