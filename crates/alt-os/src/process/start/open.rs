//! The descriptors of this process that a program started from it would
//! hold: those not closed on `exec`.

use crate::sys;

/// The descriptors past the three streams that are open and not closed
/// on `exec`.
pub(super) fn open_ones() -> Vec<sys::c_int> {
    let Ok(listed) = std::fs::read_dir("/dev/fd") else {
        return Vec::new();
    };
    // the directory's own descriptor is closed once it is read, and is
    // closed on `exec` while it is open
    let numbers: Vec<sys::c_int> = listed
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    numbers
        .into_iter()
        .filter(|fd| *fd > 2 && handed(*fd))
        .collect()
}

/// Whether `fd` is open and not closed on `exec`.
pub(super) fn handed(fd: sys::c_int) -> bool {
    // SAFETY: F_GETFD takes no argument and touches no memory
    let flags = unsafe { sys::fcntl(fd, sys::F_GETFD) };
    flags >= 0 && flags & sys::FD_CLOEXEC == 0
}
