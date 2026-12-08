//! The mark by which a directory folds case for itself, where a file
//! system has its directories fold case one by one.

use std::path::Path;

/// Whether any file system here marks its directories one by one.
pub const MARKS: bool = cfg!(target_os = "linux");

/// Whether the directory at `dir` is marked to fold case; `None` where
/// its file system has no such mark on any directory. A directory that
/// cannot be opened to be asked, and one whose file system answers the
/// question with an error of its own, are taken to have none: how names
/// are taken there is then told by asking with names.
#[cfg(target_os = "linux")]
pub fn mark_of(dir: &Path) -> Option<bool> {
    use std::os::fd::AsRawFd;
    // FS_IOC_GETFLAGS, and FS_CASEFOLD_FL among the flags it gives
    const FLAGS: alt_os::sys::c_ulong = 0x8008_6601;
    const CASEFOLD: alt_os::sys::c_long = 0x4000_0000;
    // ENOTTY, ENOSYS, EOPNOTSUPP
    const NO_FLAGS: [i32; 3] = [25, 38, 95];
    let Ok(dir) = std::fs::File::open(dir) else {
        return Some(false);
    };
    let mut flags: alt_os::sys::c_long = 0;
    // SAFETY: the request writes the flags through the pointer, which is
    // to a long that lives through the call
    let told = unsafe { alt_os::sys::ioctl(dir.as_raw_fd(), FLAGS, &raw mut flags) };
    if told == 0 {
        return Some(flags & CASEFOLD != 0);
    }
    let code = std::io::Error::last_os_error().raw_os_error();
    match code.is_some_and(|code| NO_FLAGS.contains(&code)) {
        true => None,
        false => Some(false),
    }
}

/// No file system here marks its directories.
#[cfg(not(target_os = "linux"))]
pub fn mark_of(_: &Path) -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn a_directory_that_cannot_be_asked_is_taken_to_have_no_mark() {
        let dir = alt_os::temp::tempdir().unwrap();
        assert_ne!(super::mark_of(dir.path()), Some(true));
        // nothing to open
        assert_eq!(super::mark_of(&dir.path().join("absent")), Some(false));
        // a file system that has no such mark says so of every directory
        assert_eq!(super::mark_of(std::path::Path::new("/proc")), None);
    }
}
