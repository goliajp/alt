//! macOS values and layouts; identical on x86_64 and aarch64.

use super::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

pub type mode_t = u16;
pub type nfds_t = c_uint;
/// The type of `setrlimit`'s resource argument.
pub type rlimit_resource_t = c_int;

pub const O_NONBLOCK: c_int = 0x4;
pub const O_NOFOLLOW: c_int = 0x100;
pub const O_DIRECTORY: c_int = 0x0010_0000;
pub const O_CLOEXEC: c_int = 0x0100_0000;

pub const AT_FDCWD: c_int = -2;
pub const AT_SYMLINK_NOFOLLOW: c_int = 0x0020;

pub const SIGCONT: c_int = 19;
pub const SIGSTOP: c_int = 17;

/// The `lseek` origins that find the next data and the next hole of a file.
pub const SEEK_HOLE: c_int = 3;
pub const SEEK_DATA: c_int = 4;
/// "operation not supported".
pub const ENOTSUP: c_int = 45;

/// The character-type category in the mask `newlocale` takes.
pub const LC_CTYPE_MASK: c_int = 1 << 1;
/// The `nl_langinfo` item that names the character set.
pub const CODESET: c_int = 0;

pub const RLIMIT_NOFILE: rlimit_resource_t = 8;

pub const SOL_SOCKET: c_int = 0xffff;
/// `recv` waits for nothing
pub const MSG_DONTWAIT: c_int = 0x80;
pub const SO_RCVBUF: c_int = 0x1002;
/// the option of a socket that tells the bytes in its send buffer
pub const SO_NWRITE: c_int = 0x1024;
/// the level of what a local socket alone has
pub const SOL_LOCAL: c_int = 0;
/// the process the peer of a local socket is
pub const LOCAL_PEERPID: c_int = 2;
/// what `proc_pidinfo` tells of a process as `struct proc_bsdinfo`
pub const PROC_PIDTBSDINFO: c_int = 3;
/// the state of a process that has ended and waits for its parent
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
/// the size of `struct socket_fdinfo`, and where in it are the options
/// of the socket (a `short`), its kind (an `int`), and for a local
/// socket the path it was bound at, 104 bytes ending with a zero byte
pub const SOCKET_FDINFO: usize = 792;
pub const SOCKET_FDINFO_OPTIONS: usize = 188;
pub const SOCKET_FDINFO_KIND: usize = 256;
pub const SOCKET_FDINFO_UN_PATH: usize = 282;
/// the kind of socket that is a local one
pub const SOCKINFO_UN: i32 = 3;
/// the option of a socket that listens
pub const SO_ACCEPTCONN: i16 = 0x2;

/// `socket` has no flag to close in `exec`: `fcntl` sets it after
pub const SOCK_CLOEXEC: c_int = 0;

pub const RENAME_EXCL: c_uint = 0x0000_0004;

/// `statfs::f_flags` bit: the filesystem is stored locally.
pub const MNT_LOCAL: c_int = 0x0000_1000;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct stat {
    pub st_dev: i32,
    pub st_mode: mode_t,
    pub st_nlink: u16,
    pub st_ino: u64,
    pub st_uid: u32,
    pub st_gid: u32,
    pub st_rdev: i32,
    pub st_atime: c_long,
    pub st_atime_nsec: c_long,
    pub st_mtime: c_long,
    pub st_mtime_nsec: c_long,
    pub st_ctime: c_long,
    pub st_ctime_nsec: c_long,
    pub st_birthtime: c_long,
    pub st_birthtime_nsec: c_long,
    pub st_size: i64,
    pub st_blocks: i64,
    pub st_blksize: i32,
    pub st_flags: u32,
    pub st_gen: u32,
    pub st_lspare: i32,
    pub st_qspare: [i64; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct fsid_t {
    pub val: [i32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct statfs {
    pub f_bsize: u32,
    pub f_iosize: i32,
    pub f_blocks: u64,
    pub f_bfree: u64,
    pub f_bavail: u64,
    pub f_files: u64,
    pub f_ffree: u64,
    pub f_fsid: fsid_t,
    pub f_owner: u32,
    pub f_type: u32,
    pub f_flags: u32,
    pub f_fssubtype: u32,
    pub f_fstypename: [c_char; 16],
    pub f_mntonname: [c_char; 1024],
    pub f_mntfromname: [c_char; 1024],
    pub f_flags_ext: u32,
    pub f_reserved: [u32; 7],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct statvfs {
    pub f_bsize: c_ulong,
    pub f_frsize: c_ulong,
    pub f_blocks: c_uint,
    pub f_bfree: c_uint,
    pub f_bavail: c_uint,
    pub f_files: c_uint,
    pub f_ffree: c_uint,
    pub f_favail: c_uint,
    pub f_fsid: c_ulong,
    pub f_flag: c_ulong,
    pub f_namemax: c_ulong,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct dirent {
    pub d_ino: u64,
    pub d_seekoff: u64,
    pub d_reclen: u16,
    pub d_namlen: u16,
    pub d_type: u8,
    pub d_name: [c_char; 1024],
}

#[repr(C)]
pub struct passwd {
    pub pw_name: *mut c_char,
    pub pw_passwd: *mut c_char,
    pub pw_uid: u32,
    pub pw_gid: u32,
    pub pw_change: i64,
    pub pw_class: *mut c_char,
    pub pw_gecos: *mut c_char,
    pub pw_dir: *mut c_char,
    pub pw_shell: *mut c_char,
    pub pw_expire: i64,
}

/// The address of a local socket: the path, ended by a zero byte.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct sockaddr_un {
    pub sun_len: u8,
    pub sun_family: u8,
    pub sun_path: [c_char; 104],
}

impl sockaddr_un {
    /// A local address with no path in it yet.
    pub fn local() -> Self {
        Self {
            sun_len: size_of::<Self>() as u8,
            sun_family: super::AF_UNIX as u8,
            sun_path: [0; 104],
        }
    }
}

unsafe extern "C" {
    /// The address of the calling thread's `errno`.
    #[link_name = "__error"]
    pub fn errno_location() -> *mut c_int;

    pub fn getsockopt(
        socket: c_int,
        level: c_int,
        name: c_int,
        value: *mut core::ffi::c_void,
        option_len: *mut super::socklen_t,
    ) -> c_int;
    pub fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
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
