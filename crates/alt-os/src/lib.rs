//! The operating system interface alt uses, written against the kernel and
//! the system C library directly, or against Win32.
//!
//! - [`boot`]: which boot of the machine the process runs in
//! - [`clock`]: the processor time of a thread
//! - [`dir`]: an open directory, what is in it and the directories under it
//! - [`durability`]: whether a thread's writes are fsynced
//! - [`env`]: the variables of the process in one pass
//! - [`fs`]: renaming a file over another or beside it, the identity of a
//!   file, a directory flushed to the disk, the room left on a disk
//! - [`lock`]: advisory locks on open files
//! - [`path`]: paths as bytes
//! - [`process`]: whether a process runs, and ending it
//! - `locale`: the locales the C library has installed
//! - [`random`]: bytes from the operating system's generator
//! - [`heap`]: keeping freed memory with the process
//! - [`holes`]: where a file holds data and where it has holes
//! - [`map`]: read-only file mappings
//! - [`stack`]: reporting a stack overflow of the main thread
//! - [`stdio`]: `/dev/null` on standard descriptors that start out closed
//! - `sys`: the constants, structures and functions of the C interface that
//!   the workspace calls
//! - [`temp`]: temporary files and directories
//! - `users`: the users the system knows
//! - [`zone`]: the time zone a caller is in
//!
//! Constant values and structure layouts are written out for five targets:
//! Linux with glibc and macOS, each on x86_64 and aarch64, and Windows on
//! x86_64. `sys`, `socket`, `locale` and `users` are the C
//! interface of the first four and are not there on Windows.
//!
//! Windows is Windows 10 version 1903 or Windows Server 2022, or later.
//! What sets that is the newest of what is asked of the system:
//!
//! - the ICU library of the system as one file (`icu.dll`), which [`zone`]
//!   reads the zone database from: version 1903, Server 2022. On the
//!   versions before it every named zone and the zone of the system are
//!   UTC, and nothing else here is missing down to the next
//! - the rename that replaces a file that is read-only ([`fs::replace`]):
//!   version 1809, Server 2019. On NTFS of a version before it the
//!   request is refused whole, and files are replaced by the rename that
//!   fails while the file replaced is open
//! - the rename that replaces a file that is open, and the removal of
//!   one: version 1607, Server 2016

#[cfg(not(any(
    all(
        any(all(target_os = "linux", target_env = "gnu"), target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64"),
        target_pointer_width = "64"
    ),
    all(target_os = "windows", target_arch = "x86_64")
)))]
compile_error!(
    "alt-os supports Linux (glibc) and macOS on x86_64 and aarch64, and Windows on x86_64, only"
);

pub mod boot;
pub mod clock;
pub mod dir;
pub mod durability;
pub mod env;
pub mod fs;
pub mod heap;
pub mod holes;
#[cfg(unix)]
pub mod locale;
pub mod lock;
pub mod map;
pub mod path;
pub mod process;
pub mod random;
#[cfg(unix)]
pub mod socket;
pub mod stack;
pub mod stdio;
#[cfg(unix)]
pub mod sys;
pub mod temp;
#[cfg(unix)]
pub mod users;
#[cfg(windows)]
mod win;
pub mod zone;
