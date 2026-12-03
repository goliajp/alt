//! What the kernel of macOS tells of processes, of their descriptors and
//! of their end: values, layouts and calls.

use super::super::{c_int, c_long, c_uint, c_void};

/// what `proc_pidinfo` tells of a process as `struct proc_bsdinfo`
pub const PROC_PIDTBSDINFO: c_int = 3;
/// the state of a process stopped by a signal, and of one that has
/// ended and waits for its parent
pub const SSTOP: u32 = 4;
pub const SZOMB: u32 = 5;
/// the flavor of `proc_pid_rusage` that fills `struct rusage_info_v0`
pub const RUSAGE_INFO_V0: c_int = 0;

/// What `proc_pid_rusage` tells of a process; its times are in the units
/// of the clock `mach_timebase_info` converts to nanoseconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct rusage_info_v0 {
    pub ri_uuid: [u8; 16],
    pub ri_user_time: u64,
    pub ri_system_time: u64,
    pub ri_pkg_idle_wkups: u64,
    pub ri_interrupt_wkups: u64,
    pub ri_pageins: u64,
    pub ri_wired_size: u64,
    pub ri_resident_size: u64,
    pub ri_phys_footprint: u64,
    pub ri_proc_start_abstime: u64,
    pub ri_proc_exit_abstime: u64,
}

/// The ratio of nanoseconds to the units of the absolute clock.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct mach_timebase_info_data_t {
    pub numer: u32,
    pub denom: u32,
}

/// the filter of `kevent` that tells what becomes of a process
pub const EVFILT_PROC: i16 = -5;
pub const EV_ADD: u16 = 0x1;
/// the event of [`EVFILT_PROC`] that a process has ended
pub const NOTE_EXIT: u32 = 0x8000_0000;

/// An event `kevent` is to watch for, or one it tells of.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct kevent {
    pub ident: usize,
    pub filter: i16,
    pub flags: u16,
    pub fflags: u32,
    pub data: isize,
    pub udata: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct timespec {
    pub tv_sec: i64,
    pub tv_nsec: c_long,
}

/// The `sysctl` name of what the kernel tells of one process, as
/// `struct kinfo_proc`
pub const CTL_KERN: c_int = 1;
pub const KERN_PROC: c_int = 14;
pub const KERN_PROC_PID: c_int = 1;
/// the size of `struct kinfo_proc`, and where in it the signals the
/// process discards are, as a mask whose bit `n - 1` is the signal `n`
pub const KINFO_PROC: usize = 648;
pub const KINFO_PROC_SIGIGNORE: usize = 232;
/// and the signals it catches, as the same kind of mask
pub const KINFO_PROC_SIGCATCH: usize = 236;
/// where in `struct kinfo_proc` the flags of the process are (an `int`),
/// and the flag of one that has begun to end: the kernel then has it
/// discard every signal
pub const KINFO_PROC_FLAG: usize = 32;
pub const P_WEXIT: i32 = 0x2000;

/// what `proc_pidinfo` tells of a process as the descriptors it has, as
/// `struct proc_fdinfo` each: the descriptor, then its kind
pub const PROC_PIDLISTFDS: c_int = 1;
/// the kind of descriptor that is a socket
pub const PROX_FDTYPE_SOCKET: u32 = 2;
/// what `proc_pidfdinfo` tells of a socket, as `struct socket_fdinfo`
pub const PROC_PIDFDSOCKETINFO: c_int = 3;
/// the size of `struct socket_fdinfo`, and where in it are the address
/// the kernel tells for the socket (`soi_so`, 8 bytes), its options (a
/// `short`), its kind (an `int`), and for a local socket the path it was
/// bound at, 104 bytes ending with a zero byte
pub const SOCKET_FDINFO: usize = 792;
pub const SOCKET_FDINFO_SO: usize = 160;
pub const SOCKET_FDINFO_OPTIONS: usize = 188;
pub const SOCKET_FDINFO_KIND: usize = 256;
pub const SOCKET_FDINFO_UN_PATH: usize = 282;
/// the kind of socket that is a local one
pub const SOCKINFO_UN: i32 = 3;
/// the option of a socket that listens
pub const SO_ACCEPTCONN: i16 = 0x2;

unsafe extern "C" {
    /// What the kernel tells of the process `pid`, of the kind `flavor`:
    /// the bytes it filled in, none where it tells nothing.
    pub fn proc_pidinfo(
        pid: c_int,
        flavor: c_int,
        arg: u64,
        buffer: *mut core::ffi::c_void,
        size: c_int,
    ) -> c_int;
    pub fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut rusage_info_v0) -> c_int;
    /// The numbers of the processes there are, as `c_int`s: how many it
    /// filled in, or how many there are where `buffer` is null.
    pub fn proc_listallpids(buffer: *mut c_void, size: c_int) -> c_int;
    /// What the kernel tells of the descriptor `fd` of the process `pid`,
    /// of the kind `flavor`: the bytes it filled in.
    pub fn proc_pidfdinfo(
        pid: c_int,
        fd: c_int,
        flavor: c_int,
        buffer: *mut c_void,
        size: c_int,
    ) -> c_int;
    pub fn kqueue() -> c_int;
    pub fn kevent(
        kq: c_int,
        changelist: *const kevent,
        nchanges: c_int,
        eventlist: *mut kevent,
        nevents: c_int,
        timeout: *const timespec,
    ) -> c_int;
    pub fn sysctl(
        name: *mut c_int,
        namelen: c_uint,
        oldp: *mut c_void,
        oldlenp: *mut usize,
        newp: *mut c_void,
        newlen: usize,
    ) -> c_int;
    pub fn mach_timebase_info(info: *mut mach_timebase_info_data_t) -> c_int;
}
