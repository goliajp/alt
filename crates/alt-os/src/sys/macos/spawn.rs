//! Starting a program with `posix_spawn`, and waiting for it: values,
//! layouts and calls.

use super::super::{c_char, c_int, c_short, c_void, pid_t};
use super::mode_t;

/// Both are pointers on macOS, to what `_init` makes and `_destroy` frees.
pub type posix_spawnattr_t = *mut c_void;
pub type posix_spawn_file_actions_t = *mut c_void;
/// a set of signals, whose bit `n - 1` is the signal `n`
pub type sigset_t = u32;

pub const POSIX_SPAWN_SETPGROUP: c_short = 0x0002;
pub const POSIX_SPAWN_SETSIGDEF: c_short = 0x0004;
pub const POSIX_SPAWN_SETSIGMASK: c_short = 0x0008;
/// Every descriptor is closed in the program started unless a file
/// action names it: those it is to have are given it on purpose.
pub const POSIX_SPAWN_CLOEXEC_DEFAULT: c_short = 0x4000;

pub const O_WRONLY: c_int = 0x1;
pub const WNOHANG: c_int = 1;

unsafe extern "C" {
    pub fn posix_spawn(
        pid: *mut pid_t,
        path: *const c_char,
        file_actions: *const posix_spawn_file_actions_t,
        attributes: *const posix_spawnattr_t,
        argv: *const *mut c_char,
        envp: *const *mut c_char,
    ) -> c_int;
    pub fn posix_spawnattr_init(attributes: *mut posix_spawnattr_t) -> c_int;
    pub fn posix_spawnattr_destroy(attributes: *mut posix_spawnattr_t) -> c_int;
    pub fn posix_spawnattr_setflags(attributes: *mut posix_spawnattr_t, flags: c_short) -> c_int;
    pub fn posix_spawnattr_setpgroup(attributes: *mut posix_spawnattr_t, group: pid_t) -> c_int;
    pub fn posix_spawnattr_setsigdefault(
        attributes: *mut posix_spawnattr_t,
        signals: *const sigset_t,
    ) -> c_int;
    pub fn posix_spawnattr_setsigmask(
        attributes: *mut posix_spawnattr_t,
        signals: *const sigset_t,
    ) -> c_int;
    pub fn posix_spawn_file_actions_init(actions: *mut posix_spawn_file_actions_t) -> c_int;
    pub fn posix_spawn_file_actions_destroy(actions: *mut posix_spawn_file_actions_t) -> c_int;
    pub fn posix_spawn_file_actions_adddup2(
        actions: *mut posix_spawn_file_actions_t,
        fd: c_int,
        to: c_int,
    ) -> c_int;
    pub fn posix_spawn_file_actions_addopen(
        actions: *mut posix_spawn_file_actions_t,
        fd: c_int,
        path: *const c_char,
        flags: c_int,
        mode: mode_t,
    ) -> c_int;
    pub fn posix_spawn_file_actions_addinherit_np(
        actions: *mut posix_spawn_file_actions_t,
        fd: c_int,
    ) -> c_int;
    pub fn posix_spawn_file_actions_addchdir_np(
        actions: *mut posix_spawn_file_actions_t,
        path: *const c_char,
    ) -> c_int;
    pub fn waitpid(pid: pid_t, status: *mut c_int, options: c_int) -> pid_t;
}
