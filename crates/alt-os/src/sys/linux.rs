//! Linux (glibc) values and layouts for x86_64 and aarch64.

use super::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

pub type mode_t = u32;
pub type nfds_t = c_ulong;
/// The type of `setrlimit`'s resource argument.
pub type rlimit_resource_t = c_uint;

pub const O_NONBLOCK: c_int = 0o4000;
pub const O_CLOEXEC: c_int = 0o2000000;
#[cfg(target_arch = "x86_64")]
pub const O_DIRECTORY: c_int = 0o200000;
#[cfg(target_arch = "x86_64")]
pub const O_NOFOLLOW: c_int = 0o400000;
#[cfg(target_arch = "aarch64")]
pub const O_DIRECTORY: c_int = 0o40000;
#[cfg(target_arch = "aarch64")]
pub const O_NOFOLLOW: c_int = 0o100000;

pub const AT_FDCWD: c_int = -100;
pub const AT_SYMLINK_NOFOLLOW: c_int = 0x100;

pub const SIGCONT: c_int = 18;
pub const SIGSTOP: c_int = 19;

/// The `lseek` origins that find the next data and the next hole of a file.
pub const SEEK_DATA: c_int = 3;
pub const SEEK_HOLE: c_int = 4;
/// "operation not supported" (`EOPNOTSUPP`, which `ENOTSUP` equals here).
pub const ENOTSUP: c_int = 95;
pub const EOPNOTSUPP: c_int = ENOTSUP;

/// The character-type category in the mask `newlocale` takes.
pub const LC_CTYPE_MASK: c_int = 1 << 0;
/// The `nl_langinfo` item that names the character set.
pub const CODESET: c_int = 14;

pub const RLIMIT_NOFILE: rlimit_resource_t = 7;

pub const SOL_SOCKET: c_int = 1;
/// `recv` waits for nothing
pub const MSG_DONTWAIT: c_int = 0x40;
pub const SO_RCVBUF: c_int = 8;
/// who the peer of a socket was when it connected or listened
pub const SO_PEERCRED: c_int = 17;
/// the request of `ioctl` for the bytes of a socket not yet acknowledged
pub const SIOCOUTQ: c_ulong = 0x5411;

/// `socket` makes a descriptor that is closed in a program run by `exec`
pub const SOCK_CLOEXEC: c_int = O_CLOEXEC;

pub const RENAME_NOREPLACE: c_uint = 1;

pub const MS_NOSUID: c_ulong = 0x02;
pub const MS_NODEV: c_ulong = 0x04;
pub const MS_NOEXEC: c_ulong = 0x08;
pub const MNT_DETACH: c_int = 0x2;

#[cfg(target_arch = "x86_64")]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct stat {
    pub st_dev: u64,
    pub st_ino: u64,
    pub st_nlink: u64,
    pub st_mode: mode_t,
    pub st_uid: u32,
    pub st_gid: u32,
    __pad0: c_int,
    pub st_rdev: u64,
    pub st_size: i64,
    pub st_blksize: i64,
    pub st_blocks: i64,
    pub st_atime: i64,
    pub st_atime_nsec: i64,
    pub st_mtime: i64,
    pub st_mtime_nsec: i64,
    pub st_ctime: i64,
    pub st_ctime_nsec: i64,
    __unused: [i64; 3],
}

#[cfg(target_arch = "aarch64")]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct stat {
    pub st_dev: u64,
    pub st_ino: u64,
    pub st_mode: mode_t,
    pub st_nlink: u32,
    pub st_uid: u32,
    pub st_gid: u32,
    pub st_rdev: u64,
    __pad1: u64,
    pub st_size: i64,
    pub st_blksize: i32,
    __pad2: c_int,
    pub st_blocks: i64,
    pub st_atime: i64,
    pub st_atime_nsec: i64,
    pub st_mtime: i64,
    pub st_mtime_nsec: i64,
    pub st_ctime: i64,
    pub st_ctime_nsec: i64,
    __unused: [c_int; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct fsid_t {
    __val: [c_int; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct statfs {
    pub f_type: i64,
    pub f_bsize: i64,
    pub f_blocks: u64,
    pub f_bfree: u64,
    pub f_bavail: u64,
    pub f_files: u64,
    pub f_ffree: u64,
    pub f_fsid: fsid_t,
    pub f_namelen: i64,
    pub f_frsize: i64,
    f_spare: [i64; 5],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct statvfs {
    pub f_bsize: c_ulong,
    pub f_frsize: c_ulong,
    pub f_blocks: u64,
    pub f_bfree: u64,
    pub f_bavail: u64,
    pub f_files: u64,
    pub f_ffree: u64,
    pub f_favail: u64,
    pub f_fsid: c_ulong,
    pub f_flag: c_ulong,
    pub f_namemax: c_ulong,
    __f_spare: [c_int; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct dirent {
    pub d_ino: u64,
    pub d_off: i64,
    pub d_reclen: u16,
    pub d_type: u8,
    pub d_name: [c_char; 256],
}

/// The address of a local socket: the path, ended by a zero byte.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct sockaddr_un {
    pub sun_family: u16,
    pub sun_path: [c_char; 108],
}

impl sockaddr_un {
    /// A local address with no path in it yet.
    pub fn local() -> Self {
        Self {
            sun_family: super::AF_UNIX as u16,
            sun_path: [0; 108],
        }
    }
}

#[repr(C)]
pub struct passwd {
    pub pw_name: *mut c_char,
    pub pw_passwd: *mut c_char,
    pub pw_uid: u32,
    pub pw_gid: u32,
    pub pw_gecos: *mut c_char,
    pub pw_dir: *mut c_char,
    pub pw_shell: *mut c_char,
}

unsafe extern "C" {
    /// The address of the calling thread's `errno`.
    #[link_name = "__errno_location"]
    pub fn errno_location() -> *mut c_int;

    pub fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    pub fn getsockopt(
        socket: c_int,
        level: c_int,
        name: c_int,
        value: *mut core::ffi::c_void,
        option_len: *mut super::socklen_t,
    ) -> c_int;
    pub fn mount(
        src: *const c_char,
        target: *const c_char,
        fstype: *const c_char,
        flags: c_ulong,
        data: *const c_void,
    ) -> c_int;
    pub fn umount2(target: *const c_char, flags: c_int) -> c_int;
    pub fn inotify_init1(flags: c_int) -> c_int;
    pub fn inotify_add_watch(fd: c_int, pathname: *const c_char, mask: u32) -> c_int;
    pub fn inotify_rm_watch(fd: c_int, wd: c_int) -> c_int;
    fn syscall(number: c_long, ...) -> c_long;
}

#[cfg(target_arch = "x86_64")]
const SYS_RENAMEAT2: c_long = 316;
#[cfg(target_arch = "aarch64")]
const SYS_RENAMEAT2: c_long = 276;

/// Renames `oldpath` to `newpath` as `flags` say; 0, or -1 with `errno`
/// set, `ENOSYS` before Linux 3.15. The kernel is asked by number: the C
/// library has a function of this name only from glibc 2.28 on.
///
/// # Safety
///
/// Both paths must be NUL-terminated strings.
pub unsafe fn renameat2(
    olddirfd: c_int,
    oldpath: *const c_char,
    newdirfd: c_int,
    newpath: *const c_char,
    flags: c_uint,
) -> c_int {
    // SAFETY: the kernel reads the two strings, which the caller vouches for
    unsafe { syscall(SYS_RENAMEAT2, olddirfd, oldpath, newdirfd, newpath, flags) as c_int }
}

/// the same number on every architecture
const SYS_PIDFD_OPEN: c_long = 434;

/// A descriptor of the process `pid`, closed in a program run by `exec`,
/// that reads as ready once the process has ended; -1 with `errno` set
/// where it cannot be had, `ESRCH` where there is no such process. The
/// kernel is asked by number: the C library has a function of this name
/// only from glibc 2.36 on.
pub fn pidfd_open(pid: super::pid_t) -> c_int {
    // SAFETY: the call takes no pointers
    unsafe { syscall(SYS_PIDFD_OPEN, pid, 0 as c_uint) as c_int }
}

/// the same number on every architecture
const SYS_PIDFD_SEND_SIGNAL: c_long = 424;

/// Sends `signal` to the process `pidfd` is a descriptor of, and to no
/// other that has its number since; 0, or -1 with `errno` set. From
/// Linux 5.1 on; asked by number as [`pidfd_open`] is.
pub fn pidfd_send_signal(pidfd: c_int, signal: c_int) -> c_int {
    let info: *const c_void = core::ptr::null();
    // SAFETY: no information is passed with the signal: the pointer is
    // null, which the call takes
    unsafe { syscall(SYS_PIDFD_SEND_SIGNAL, pidfd, signal, info, 0 as c_uint) as c_int }
}

#[cfg(target_arch = "x86_64")]
const SYS_GETDENTS64: c_long = 217;
#[cfg(target_arch = "aarch64")]
const SYS_GETDENTS64: c_long = 61;

/// Fills `buf` with directory entries, each laid out as [`dirent`] with
/// a name of its own length; returns the bytes written, 0 at the end and
/// -1 with `errno` set on failure. The kernel is asked by number: the C
/// library has a function of this name only from glibc 2.30 on.
///
/// # Safety
///
/// `buf` must be writable for `len` bytes.
pub unsafe fn getdents64(fd: c_int, buf: *mut c_void, len: usize) -> isize {
    // SAFETY: the kernel writes at most `len` bytes to `buf`, which the
    // caller vouches for
    unsafe { syscall(SYS_GETDENTS64, fd, buf, len) as isize }
}
