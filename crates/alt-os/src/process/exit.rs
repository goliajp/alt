//! The end of a process, waited for as the system tells of it, and
//! whether a process discards a signal it is sent.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

use crate::sys;

/// A watch on the end of a process, made while it runs: the system tells
/// of the end of that process, and of no other that is given its number
/// afterwards. A watch holds no number: once the process has ended and
/// its parent has asked about it, the number is given to others as any
/// other is.
///
/// Linux has a descriptor for a process from 5.3 on. On an older kernel,
/// or where the call is refused, as a filter of system calls that knows
/// it not refuses it in older container runtimes, the process is looked
/// at by its number every 10 ms instead: one that ends, and
/// whose number is given to another process between two looks, is taken
/// to go on, and the wait for it lasts as long as it is given then.
pub struct Exit {
    id: u32,
    watch: os::Watch,
}

/// How often a process watched by its number alone is looked at.
#[cfg(target_os = "linux")]
const LOOK_EVERY: Duration = Duration::from_millis(10);

impl Exit {
    /// A watch on the end of the process `id`; `None` where it has ended
    /// already, or there is no such process.
    pub fn watch(id: u32) -> io::Result<Option<Exit>> {
        let Ok(pid) = sys::pid_t::try_from(id) else {
            return Ok(None);
        };
        let Some(watch) = os::watch(pid)? else {
            return Ok(None);
        };
        // one that ended before it was watched may not be told of again
        match super::ended(id) {
            true => Ok(None),
            false => Ok(Some(Exit { id, watch })),
        }
    }

    /// Waits for the process to end, no longer than `within`: whether it
    /// has.
    pub fn wait(&self, within: Duration) -> io::Result<bool> {
        let until = Instant::now() + within;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match os::wait(self, left) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                told => return told,
            }
        }
    }

    /// Sends the process `signal`. On Linux with a descriptor of the
    /// process, it reaches that process or none, whoever has its number
    /// by then; elsewhere it goes by the number.
    pub fn signal(&self, signal: sys::c_int) -> io::Result<()> {
        os::signal(self, signal)
    }

    /// Waits for the process, looked at by its number, to end, no longer
    /// than `within`.
    #[cfg(target_os = "linux")]
    fn looked_at(&self, within: Duration) -> bool {
        let until = Instant::now() + within;
        loop {
            if super::ended(self.id) {
                return true;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            std::thread::sleep(left.min(LOOK_EVERY));
        }
    }

    /// Sends the process `signal` by its number.
    fn by_number(&self, signal: sys::c_int) -> io::Result<()> {
        sys::kill(self.id as sys::pid_t, signal)
    }
}

const ESRCH: i32 = 3;

/// Whether the process `id` discards the signal `signal`: sent it, it
/// goes on as though it was not. One that catches it, or that it ends,
/// does not; nor one that has begun to end, or has ended, whatever it
/// did before; nor one that cannot be asked about.
pub fn ignores(id: u32, signal: sys::c_int) -> bool {
    let Some(bit) = u32::try_from(signal - 1).ok().filter(|bit| *bit < 32) else {
        return false;
    };
    os::ignored(id).is_some_and(|mask| mask & (1 << bit) != 0)
}

#[cfg(target_os = "linux")]
mod os {
    use super::*;

    const ENOSYS: i32 = 38;
    const EPERM: i32 = 1;

    pub enum Watch {
        /// a descriptor of the process, which reads as ready once it has
        /// ended
        Told(OwnedFd),
        /// none could be had: the process is looked at by its number
        Looked,
    }

    pub fn watch(pid: sys::pid_t) -> io::Result<Option<Watch>> {
        match sys::pidfd_open(pid) {
            -1 => match io::Error::last_os_error() {
                gone if gone.raw_os_error() == Some(ESRCH) => Ok(None),
                // a kernel before 5.3, or a filter that refuses the call
                lacking if matches!(lacking.raw_os_error(), Some(ENOSYS | EPERM)) => {
                    Ok(Some(Watch::Looked))
                }
                failed => Err(failed),
            },
            // SAFETY: the descriptor was just made and nothing else owns it
            fd => Ok(Some(Watch::Told(unsafe { OwnedFd::from_raw_fd(fd) }))),
        }
    }

    pub fn wait(exit: &Exit, within: Duration) -> io::Result<bool> {
        let Watch::Told(watch) = &exit.watch else {
            return Ok(exit.looked_at(within));
        };
        let mut fds = [sys::pollfd {
            fd: watch.as_raw_fd(),
            events: sys::POLLIN,
            revents: 0,
        }];
        let ms = i32::try_from(within.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: the array is as long as it is said to be
        match unsafe { sys::poll(fds.as_mut_ptr(), 1, ms) } {
            -1 => Err(io::Error::last_os_error()),
            0 => Ok(false),
            _ => Ok(true),
        }
    }

    pub fn signal(exit: &Exit, signal: sys::c_int) -> io::Result<()> {
        let Watch::Told(watch) = &exit.watch else {
            return exit.by_number(signal);
        };
        match sys::pidfd_send_signal(watch.as_raw_fd(), signal) {
            0 => Ok(()),
            _ => match io::Error::last_os_error() {
                // refused by a filter that lets the descriptor be had
                lacking if matches!(lacking.raw_os_error(), Some(ENOSYS | EPERM)) => {
                    exit.by_number(signal)
                }
                failed => Err(failed),
            },
        }
    }

    /// The mask of the signals the process discards, whose bit `n - 1`
    /// is the signal `n`.
    pub fn ignored(id: u32) -> Option<u32> {
        let status = std::fs::read_to_string(format!("/proc/{id}/status")).ok()?;
        let line = status
            .lines()
            .find_map(|line| line.strip_prefix("SigIgn:"))?;
        let mask = u64::from_str_radix(line.trim(), 16).ok()?;
        Some(mask as u32)
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;

    fn event(pid: sys::pid_t) -> sys::kevent {
        sys::kevent {
            ident: pid as usize,
            filter: sys::EVFILT_PROC,
            flags: sys::EV_ADD,
            fflags: sys::NOTE_EXIT,
            data: 0,
            udata: std::ptr::null_mut(),
        }
    }

    /// a queue that tells of the end of the process
    pub type Watch = OwnedFd;

    pub fn watch(pid: sys::pid_t) -> io::Result<Option<Watch>> {
        // SAFETY: kqueue takes no pointers
        let kq = unsafe { sys::kqueue() };
        if kq == -1 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the descriptor was just made and nothing else owns it;
        // a queue is not handed to a program run by `exec`
        let kq = unsafe { OwnedFd::from_raw_fd(kq) };
        let change = event(pid);
        let none = std::ptr::null_mut();
        // SAFETY: one change is read from where it is said to be, and no
        // event is written
        let rc = unsafe { sys::kevent(kq.as_raw_fd(), &change, 1, none, 0, std::ptr::null()) };
        match rc {
            -1 => match io::Error::last_os_error() {
                gone if gone.raw_os_error() == Some(ESRCH) => Ok(None),
                failed => Err(failed),
            },
            _ => Ok(Some(kq)),
        }
    }

    pub fn signal(exit: &Exit, signal: sys::c_int) -> io::Result<()> {
        exit.by_number(signal)
    }

    pub fn wait(exit: &Exit, within: Duration) -> io::Result<bool> {
        let watch = &exit.watch;
        let timeout = sys::timespec {
            tv_sec: i64::try_from(within.as_secs()).unwrap_or(i64::MAX),
            tv_nsec: sys::c_long::from(within.subsec_nanos()),
        };
        let mut told = event(0);
        // SAFETY: one event is written where it is said to be, and the
        // time to wait is read from where it is
        let rc = unsafe {
            sys::kevent(
                watch.as_raw_fd(),
                std::ptr::null(),
                0,
                &mut told,
                1,
                &timeout,
            )
        };
        match rc {
            -1 => Err(io::Error::last_os_error()),
            0 => Ok(false),
            _ => Ok(true),
        }
    }

    pub fn ignored(id: u32) -> Option<u32> {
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
        if rc != 0 || size != sys::KINFO_PROC {
            return None;
        }
        let flag = sys::KINFO_PROC_FLAG;
        let flags = i32::from_ne_bytes(info[flag..flag + 4].try_into().ok()?);
        // the mask of one that is ending says nothing of what it did
        if flags & sys::P_WEXIT != 0 {
            return Some(0);
        }
        let at = sys::KINFO_PROC_SIGIGNORE;
        Some(u32::from_ne_bytes(info[at..at + 4].try_into().ok()?))
    }
}
