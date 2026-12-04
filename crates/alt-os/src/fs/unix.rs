use super::Flushed;
use crate::sys;
use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))
}

pub fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    let (from_c, to_c) = (c_path(from)?, c_path(to)?);
    // SAFETY: both paths are NUL-terminated strings that outlive the call
    #[cfg(target_os = "linux")]
    let result = unsafe {
        sys::renameat2(
            sys::AT_FDCWD,
            from_c.as_ptr(),
            sys::AT_FDCWD,
            to_c.as_ptr(),
            sys::RENAME_NOREPLACE,
        )
    };
    // SAFETY: as above
    #[cfg(target_os = "macos")]
    let result = unsafe { sys::renamex_np(from_c.as_ptr(), to_c.as_ptr(), sys::RENAME_EXCL) };
    if result == 0 {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    const ENOSYS: i32 = 38;
    #[cfg(target_os = "macos")]
    const ENOSYS: i32 = 78;
    const EINVAL: i32 = 22;
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        // the kernel or the filesystem has no exclusive rename: a file gets
        // the new name by a hard link, which also refuses an existing name;
        // a directory by an empty one made there, which refuses it too, and
        // which a rename then replaces, as it replaces no directory that
        // holds anything
        Some(ENOSYS | EINVAL) if std::fs::symlink_metadata(from)?.is_dir() => {
            std::fs::create_dir(to)?;
            std::fs::rename(from, to).inspect_err(|_| {
                let _ = std::fs::remove_dir(to);
            })
        }
        Some(ENOSYS | EINVAL) => {
            std::fs::hard_link(from, to)?;
            let _ = std::fs::remove_file(from);
            Ok(())
        }
        _ => Err(error),
    }
}

/// Whether the file system answered a flush by saying it has none.
fn unsupported(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(sys::EINVAL | sys::ENOTSUP))
}

pub fn sync_dir(directory: &Path) -> io::Result<Flushed> {
    let directory = File::open(directory)?;
    let asked = directory.sync_all();
    // where the drive cannot be made to write out its cache, the file
    // system is still asked for what it holds itself
    #[cfg(target_os = "macos")]
    let asked = match asked {
        Err(error) if unsupported(&error) => {
            // SAFETY: the descriptor is open through the call
            match unsafe { sys::fsync(directory.as_raw_fd()) } {
                0 => Ok(()),
                _ => Err(io::Error::last_os_error()),
            }
        }
        asked => asked,
    };
    match asked {
        Ok(()) => Ok(Flushed::Done),
        Err(error) if unsupported(&error) => Ok(Flushed::Unsupported),
        Err(error) => Err(error),
    }
}

pub fn identity(file: &File) -> io::Result<(u64, u128)> {
    let told = file.metadata()?;
    Ok((told.dev(), told.ino().into()))
}

pub fn available(directory: &Path) -> io::Result<u64> {
    let directory = File::open(directory)?;
    let mut told = std::mem::MaybeUninit::<sys::statvfs>::uninit();
    // SAFETY: fstatvfs writes the structure it is pointed to where it
    // succeeds, and the descriptor is open through the call
    if unsafe { sys::fstatvfs(directory.as_raw_fd(), told.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded and filled every field
    let told = unsafe { told.assume_init() };
    let bytes = told.f_frsize as u128 * told.f_bavail as u128;
    Ok(bytes.min(u64::MAX.into()) as u64)
}
