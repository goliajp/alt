//! The descriptors this process was started with past its three streams
//! that are not closed on `exec`: what its parent handed it. A program
//! started from here gets them too, as it would on Linux and from git: a
//! script `alt rebase --exec` runs writes to the descriptor its caller
//! opened for it, and a build gets the jobserver `make` handed down.
//!
//! They are asked for before `main`, when no thread can be making a
//! descriptor that is not yet closed on `exec`, with the file each is.
//! One of them that is closed later and whose number is taken again is
//! handed to none: the file at the number is another, even where it is
//! not yet closed on `exec`, as a descriptor is for a moment after it is
//! made on macOS.

use super::open::{handed, open_ones};
use crate::sys;
use std::sync::OnceLock;

/// A descriptor and the file it is, by its device and inode.
type Noted = (sys::c_int, (i64, u64));

static NOTED: OnceLock<Vec<Noted>> = OnceLock::new();

extern "C" fn note() {
    let noted = open_ones().into_iter();
    let _ = NOTED.set(noted.filter_map(|fd| Some((fd, file(fd)?))).collect());
}

/// The device and the inode of the file `fd` is, where it is open.
fn file(fd: sys::c_int) -> Option<(i64, u64)> {
    let mut stat = std::mem::MaybeUninit::<sys::stat>::uninit();
    // SAFETY: fstat writes no more than a `stat` where it is pointed
    if unsafe { sys::fstat(fd, stat.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: fstat filled it in, having succeeded
    let stat = unsafe { stat.assume_init() };
    Some((i64::from(stat.st_dev), stat.st_ino))
}

// run by the loader before `main`, as every initializer of the image is
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static NOTE: extern "C" fn() = note;

/// Those of the descriptors this process was started with that are
/// still open and not closed on `exec`.
pub(super) fn inherited() -> impl Iterator<Item = sys::c_int> {
    let noted = NOTED.get().map(Vec::as_slice).unwrap_or_default();
    still(noted)
}

/// Those of `noted` that are open, not closed on `exec`, and still the
/// file they were.
fn still(noted: &[Noted]) -> impl Iterator<Item = sys::c_int> {
    let same = |(fd, was): &&Noted| handed(*fd) && file(*fd) == Some(*was);
    noted.iter().filter(same).map(|(fd, _)| *fd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, IntoRawFd};

    /// A number noted that is another file's by now, not closed on
    /// `exec`, as it is where the descriptor noted was closed and the
    /// number taken again: that one is handed to none. The number is
    /// never free meanwhile, for another test to take.
    #[test]
    fn a_number_another_file_took_again_is_not_taken_for_the_one_noted() {
        let (read, write) = std::io::pipe().unwrap();
        let fd = write.into_raw_fd();
        // SAFETY: F_SETFD takes no pointers
        assert_eq!(unsafe { sys::fcntl(fd, sys::F_SETFD, 0) }, 0);
        let noted = [(fd, file(fd).unwrap())];
        assert_eq!(still(&noted).collect::<Vec<_>>(), [fd]);
        let other = std::fs::File::open("/dev/null").unwrap();
        // SAFETY: dup2 takes no pointers; it closes the pipe at `fd` and
        // puts the other file there at once, not closed on `exec`
        assert_eq!(unsafe { sys::dup2(other.as_raw_fd(), fd) }, fd);
        assert!(handed(fd));
        assert_eq!(still(&noted).count(), 0);
        // SAFETY: the descriptor is this test's own, and closed once
        unsafe { sys::close(fd) };
        drop(read);
    }
}
