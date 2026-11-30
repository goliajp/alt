//! What decides how a directory takes names: the volume it is on, and,
//! on a volume whose directories fold case each for itself, the
//! directory. Two directories of one kind take names alike, and a
//! directory made in one is of its kind.

use std::path::Path;

/// The kind of a directory: its volume, and whether it is marked to
/// fold case where a volume marks its directories one by one.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::native) struct Kind {
    volume: u64,
    marked: bool,
}

impl Kind {
    /// The kind of the directory at `dir`, which is on `volume`.
    pub(super) fn of(dir: &Path, volume: u64) -> std::io::Result<Kind> {
        let marked = marked(dir)?;
        Ok(Kind { volume, marked })
    }

    /// The kind of the directory at `dir`.
    pub(super) fn at(dir: &Path) -> std::io::Result<Kind> {
        use std::os::unix::fs::MetadataExt;
        Kind::of(dir, dir.symlink_metadata()?.dev())
    }
}

/// Whether the directory at `dir` is marked to fold case. A file system
/// that has no such mark on its directories says so, and folds case in
/// all of them or in none.
#[cfg(target_os = "linux")]
fn marked(dir: &Path) -> std::io::Result<bool> {
    use std::os::fd::AsRawFd;
    // FS_IOC_GETFLAGS, and FS_CASEFOLD_FL among the flags it gives
    const FLAGS: alt_os::sys::c_ulong = 0x8008_6601;
    const CASEFOLD: alt_os::sys::c_long = 0x4000_0000;
    // ENOTTY, ENOSYS, EOPNOTSUPP
    const NO_FLAGS: [i32; 3] = [25, 38, 95];
    let dir = std::fs::File::open(dir)?;
    let mut flags: alt_os::sys::c_long = 0;
    // SAFETY: the request writes the flags through the pointer, which is
    // to a long that lives through the call
    let told = unsafe { alt_os::sys::ioctl(dir.as_raw_fd(), FLAGS, &raw mut flags) };
    if told == 0 {
        return Ok(flags & CASEFOLD != 0);
    }
    let failed = std::io::Error::last_os_error();
    match failed.raw_os_error() {
        Some(code) if NO_FLAGS.contains(&code) => Ok(false),
        _ => Err(failed),
    }
}

#[cfg(not(target_os = "linux"))]
fn marked(_: &Path) -> std::io::Result<bool> {
    Ok(false)
}
