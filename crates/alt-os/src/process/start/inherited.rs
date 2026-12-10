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

use super::open::{handed, open_ones};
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

/// Those of the descriptors this process was started with that are
/// still open and not closed on `exec`.
pub(super) fn inherited() -> impl Iterator<Item = sys::c_int> {
    let noted = NOTED.get().map(Vec::as_slice).unwrap_or_default();
    noted.iter().copied().filter(|fd| handed(*fd))
}
