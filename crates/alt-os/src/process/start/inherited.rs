//! The descriptors this process was started with past its three streams
//! that are not closed on `exec`: what its parent handed it. A program
//! started from here gets them too, as it would on Linux and from git: a
//! script `alt rebase --exec` runs writes to the descriptor its caller
//! opened for it, and a build gets the jobserver `make` handed down.
//!
//! They are asked for before `main`, when no thread can be making a
//! descriptor that is not yet closed on `exec`; one of them that is
//! closed later and whose number is taken again by a descriptor closed on
//! `exec` is handed to none.

use crate::sys;
use std::sync::OnceLock;

static NOTED: OnceLock<Vec<sys::c_int>> = OnceLock::new();

extern "C" fn note() {
    let _ = NOTED.set(open_ones());
}

// run by the loader before `main`, as every initializer of the image is
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static NOTE: extern "C" fn() = note;

/// The descriptors past the three streams that are open and not closed
/// on `exec`.
fn open_ones() -> Vec<sys::c_int> {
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
fn handed(fd: sys::c_int) -> bool {
    // SAFETY: F_GETFD takes no argument and touches no memory
    let flags = unsafe { sys::fcntl(fd, sys::F_GETFD) };
    flags >= 0 && flags & sys::FD_CLOEXEC == 0
}

/// Those of the descriptors this process was started with that are
/// still open and not closed on `exec`.
pub(super) fn inherited() -> impl Iterator<Item = sys::c_int> {
    let noted = NOTED.get().map(Vec::as_slice).unwrap_or_default();
    noted.iter().copied().filter(|fd| handed(*fd))
}
