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
/// sent to it as a whole until something else comes first: each of its
/// threads blocks the signal, or waits in the kernel where no signal
/// reaches it. Not where it cannot be asked about, nor on macOS.
pub fn held_off(id: u32, signal: sys::c_int) -> bool {
    os::threads(id).is_some_and(|each| holds_off(&each, signal))
}

/// Whether none of the threads `each`, by its state and the signals it
/// blocks, takes `signal`.
fn holds_off(each: &[(u8, u64)], signal: sys::c_int) -> bool {
    let off = |(state, blocked): &(u8, u64)| *state == b'D' || has(Some(*blocked), signal);
    !each.is_empty() && each.iter().all(off)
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

    /// The state in the stat file `stat` of a process or a thread: the
    /// first field behind the name, which is in brackets and may hold any
    /// byte.
    fn state_in(stat: &Path) -> Option<u8> {
        let stat = std::fs::read(stat).ok()?;
        let behind = stat.iter().rposition(|byte| *byte == b')')?;
        stat.get(behind + 2).copied()
    }

    /// The state of the process `id` as the kernel tells it.
    fn state(id: u32) -> Option<u8> {
        state_in(Path::new(&format!("/proc/{id}/stat")))
    }

    pub fn stopped_by_signal(id: u32) -> bool {
        state(id) == Some(b'T')
    }

    pub fn trace_stopped(id: u32) -> bool {
        state(id) == Some(b't')
    }

    /// The state of each thread of the process `id` and the signals it
    /// blocks; none where a thread that is still there could not be asked
    /// about. One that ended meanwhile is left out: it takes no signal.
    pub fn threads(id: u32) -> Option<Vec<(u8, u64)>> {
        let tasks = std::fs::read_dir(format!("/proc/{id}/task")).ok()?;
        let each = tasks.filter_map(|task| {
            let Ok(task) = task else { return Some(None) };
            let task = task.path();
            let state = state_in(&task.join("stat"));
            match state.zip(mask_in(&task.join("status"), "SigBlk:")) {
                None if !task.exists() => None,
                told => Some(told),
            }
        });
        each.collect()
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

    pub fn threads(_: u32) -> Option<Vec<(u8, u64)>> {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A thread that waits in the kernel takes no signal, whichever
    /// thread of the process it is; one that sleeps where a signal wakes
    /// it and does not block the signal takes it.
    #[test]
    fn a_signal_is_held_off_only_where_no_thread_can_take_it() {
        let term = 1 << (sys::SIGTERM - 1);
        let held: [&[(u8, u64)]; 3] = [
            &[(b'S', term), (b'D', 0)],
            &[(b'D', 0), (b'S', term)],
            &[(b'D', 0)],
        ];
        for each in held {
            assert!(holds_off(each, sys::SIGTERM), "{each:?}");
        }
        let taken: [&[(u8, u64)]; 3] = [&[(b'D', 0), (b'S', 0)], &[(b'S', 0), (b'S', term)], &[]];
        for each in taken {
            assert!(!holds_off(each, sys::SIGTERM), "{each:?}");
        }
    }

    /// Each thread of this process is told of, with its state.
    #[cfg(target_os = "linux")]
    #[test]
    fn each_thread_is_told_of() {
        let (said, heard) = std::sync::mpsc::channel::<()>();
        let other = std::thread::spawn(move || heard.recv());
        let each = os::threads(std::process::id()).unwrap();
        assert!(each.len() >= 2, "{each:?}");
        assert!(
            each.iter().all(|(state, _)| b"RSD".contains(state)),
            "{each:?}"
        );
        said.send(()).unwrap();
        other.join().unwrap().unwrap();
    }

    /// A thread that ends while the threads are asked about is left out,
    /// not taken for one that could not be asked about.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_thread_that_ends_meanwhile_is_left_out() {
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ending = done.clone();
        let churn = std::thread::spawn(move || {
            while !ending.load(std::sync::atomic::Ordering::Relaxed) {
                let short: Vec<_> = (0..8).map(|_| std::thread::spawn(|| ())).collect();
                short.into_iter().for_each(|one| one.join().unwrap());
            }
        });
        let asked = (0..2000).filter(|_| os::threads(std::process::id()).is_none());
        let unanswered = asked.count();
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        churn.join().unwrap();
        assert_eq!(unanswered, 0);
    }
}
