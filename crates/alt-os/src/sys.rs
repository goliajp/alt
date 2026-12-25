//! The part of the C system interface the workspace calls.
//!
//! Names follow the C headers. Values and layouts that differ between Linux
//! and macOS, or between x86_64 and aarch64, live in the per-system modules
//! and are re-exported here.

#![expect(
    non_camel_case_types,
    reason = "types keep the names they have in the C headers"
)]

pub use core::ffi::{c_char, c_int, c_long, c_short, c_uint, c_ulong, c_void};
use std::{
    io,
    os::fd::{AsFd, AsRawFd},
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;

pub type pid_t = i32;
pub type uid_t = u32;
pub type socklen_t = u32;
/// A signal handler as `signal` takes it: the address of an
/// `extern "C" fn(c_int)`.
pub type sighandler_t = usize;

pub const O_RDONLY: c_int = 0;

pub const LOCK_SH: c_int = 1;
pub const LOCK_EX: c_int = 2;
pub const LOCK_NB: c_int = 4;
pub const LOCK_UN: c_int = 8;

pub const SIGINT: c_int = 2;
pub const SIGKILL: c_int = 9;
pub const SIGPIPE: c_int = 13;
pub const SIGTERM: c_int = 15;
/// The `signal` handler value that discards a signal.
pub const SIG_IGN: sighandler_t = 1;

pub const POLLIN: c_short = 0x1;
pub const POLLOUT: c_short = 0x4;
/// `recv` leaves what it reads to be read again
pub const MSG_PEEK: c_int = 0x2;

pub const AF_UNIX: c_int = 1;
pub const SOCK_STREAM: c_int = 1;
pub const F_GETFD: c_int = 1;
pub const F_SETFD: c_int = 2;
pub const F_GETFL: c_int = 3;
pub const F_SETFL: c_int = 4;
pub const FD_CLOEXEC: c_int = 1;
/// `access` asks whether the file may be run
pub const X_OK: c_int = 1;
/// `access` asks whether the file may be written
pub const W_OK: c_int = 2;

pub const EPERM: c_int = 1;
pub const ENOENT: c_int = 2;
pub const EACCES: c_int = 13;
pub const ENXIO: c_int = 6;
pub const EINVAL: c_int = 22;
pub const ENOTTY: c_int = 25;
pub const EMLINK: c_int = 31;

pub const S_IFMT: mode_t = 0o17_0000;
pub const S_IFDIR: mode_t = 0o4_0000;
pub const S_IFREG: mode_t = 0o10_0000;
pub const S_IFLNK: mode_t = 0o12_0000;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct rlimit {
    pub rlim_cur: u64,
    pub rlim_max: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct pollfd {
    pub fd: c_int,
    pub events: c_short,
    pub revents: c_short,
}

/// An open directory stream; only ever handled through a pointer.
pub enum DIR {}

mod raw {
    use super::{c_int, pid_t};

    unsafe extern "C" {
        pub fn flock(fd: c_int, operation: c_int) -> c_int;
        pub fn kill(pid: pid_t, signal: c_int) -> c_int;
    }
}

/// Applies or removes an advisory lock on the open file description behind
/// `file`. `operation` is `LOCK_SH`, `LOCK_EX` or `LOCK_UN`, optionally
/// combined with `LOCK_NB`; with `LOCK_NB` a held lock is reported as
/// [`io::ErrorKind::WouldBlock`].
pub fn flock(file: &impl AsFd, operation: c_int) -> io::Result<()> {
    // SAFETY: the descriptor is open for the duration of the borrow, and
    // flock reads no memory
    if unsafe { raw::flock(file.as_fd().as_raw_fd(), operation) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Sends `signal` to a process (`pid > 0`) or a process group (`pid < 0`).
/// Signal `0` sends nothing and only reports whether the target exists.
pub fn kill(pid: pid_t, signal: c_int) -> io::Result<()> {
    // SAFETY: kill takes no pointers; its effect on other processes is
    // outside this process's memory
    if unsafe { raw::kill(pid, signal) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Makes the process discard `signum` from now on: a write to a closed pipe
/// then fails with an error instead of ending the process.
pub fn ignore_signal(signum: c_int) {
    // SAFETY: installing the ignore disposition runs no handler code and
    // takes no pointers
    unsafe { signal(signum, SIG_IGN) };
}

/// Sets the calling thread's `errno` to zero, for the calls that report an
/// error only through it.
pub fn clear_errno() {
    // SAFETY: the C library returns a valid pointer to this thread's errno
    unsafe { *errno_location() = 0 };
}

/// What the system calls the failure `error` reports, without the number
/// `io::Error` adds to it in print; what the error says of itself where
/// it reports none of the system's.
pub fn error_text(error: &io::Error) -> String {
    let Some(number) = error.raw_os_error() else {
        return error.to_string();
    };
    let mut text = [0u8; 256];
    // SAFETY: the buffer is writable for the length given, and the C
    // library ends what it writes there with a zero byte
    let found = unsafe { strerror_r(number, text.as_mut_ptr().cast(), text.len()) };
    if found != 0 {
        return error.to_string();
    }
    let end = text
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(text.len());
    String::from_utf8_lossy(&text[..end]).into_owned()
}

unsafe extern "C" {
    pub safe fn geteuid() -> uid_t;
    /// The POSIX one, which fills the buffer: glibc has another by this name.
    #[cfg_attr(
        all(target_os = "linux", target_env = "gnu"),
        link_name = "__xpg_strerror_r"
    )]
    pub fn strerror_r(errnum: c_int, buf: *mut c_char, buflen: usize) -> c_int;
    pub fn getpwnam_r(
        name: *const c_char,
        pwd: *mut passwd,
        buf: *mut c_char,
        buflen: usize,
        result: *mut *mut passwd,
    ) -> c_int;

    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "close$NOCANCEL"
    )]
    pub fn close(fd: c_int) -> c_int;
    pub fn dup2(oldfd: c_int, newfd: c_int) -> c_int;
    pub fn fsync(fd: c_int) -> c_int;
    pub fn openat(dirfd: c_int, pathname: *const c_char, flags: c_int, ...) -> c_int;
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "fstatat$INODE64"
    )]
    pub fn fstatat(dirfd: c_int, pathname: *const c_char, buf: *mut stat, flags: c_int) -> c_int;
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "fstat$INODE64"
    )]
    pub fn fstat(fd: c_int, buf: *mut stat) -> c_int;
    pub fn readlinkat(
        dirfd: c_int,
        pathname: *const c_char,
        buf: *mut c_char,
        bufsiz: usize,
    ) -> isize;
    pub fn mkfifo(path: *const c_char, mode: mode_t) -> c_int;
    /// `off_t` is 64 bits wide on every target this crate supports.
    pub fn lseek(fd: c_int, offset: i64, whence: c_int) -> i64;

    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "fdopendir$INODE64"
    )]
    pub fn fdopendir(fd: c_int) -> *mut DIR;
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "readdir$INODE64"
    )]
    pub fn readdir(dirp: *mut DIR) -> *mut dirent;
    pub fn closedir(dirp: *mut DIR) -> c_int;

    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "fstatfs$INODE64"
    )]
    pub fn fstatfs(fd: c_int, buf: *mut statfs) -> c_int;
    pub fn fstatvfs(fd: c_int, buf: *mut statvfs) -> c_int;

    pub fn getrlimit(resource: rlimit_resource_t, rlim: *mut rlimit) -> c_int;
    pub fn setrlimit(resource: rlimit_resource_t, rlim: *const rlimit) -> c_int;
    pub fn signal(signum: c_int, handler: sighandler_t) -> sighandler_t;
    pub fn poll(fds: *mut pollfd, nfds: nfds_t, timeout: c_int) -> c_int;
    pub fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    pub fn connect(socket: c_int, address: *const c_void, address_len: socklen_t) -> c_int;
    pub fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    pub fn access(path: *const c_char, mode: c_int) -> c_int;
    pub fn recv(socket: c_int, buffer: *mut c_void, length: usize, flags: c_int) -> isize;
    pub fn setsockopt(
        socket: c_int,
        level: c_int,
        name: c_int,
        value: *const c_void,
        option_len: socklen_t,
    ) -> c_int;
    pub fn gethostname(name: *mut c_char, len: usize) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_of_the_system_is_named_without_its_number() {
        let missing = std::fs::read("/nowhere/at/all").unwrap_err();
        assert_eq!(error_text(&missing), "No such file or directory");
        let own = io::Error::other("of its own");
        assert_eq!(error_text(&own), "of its own");
    }
}
