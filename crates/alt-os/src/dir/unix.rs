use super::{Kind, Stat};
use crate::sys;
use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ENOENT: i32 = 2;
const ENOTDIR: i32 = 20;
#[cfg(target_os = "linux")]
const ELOOP: i32 = 40;
#[cfg(target_os = "macos")]
const ELOOP: i32 = 62;

const DT_UNKNOWN: u8 = 0;
const DT_DIR: u8 = 4;
const DT_REG: u8 = 8;
const DT_LNK: u8 = 10;

#[derive(Debug)]
pub struct Dir(File);

/// An entry by its name in the directory it was listed in.
pub struct More<'a> {
    directory: &'a Dir,
    name: &'a CStr,
}

/// The instant so many seconds and nanoseconds after the epoch, or before
/// it.
fn instant(seconds: i64, nanoseconds: i64) -> SystemTime {
    let nanoseconds = Duration::from_nanos(nanoseconds as u64);
    match u64::try_from(seconds) {
        Ok(seconds) => UNIX_EPOCH + Duration::from_secs(seconds) + nanoseconds,
        Err(_) => UNIX_EPOCH - Duration::from_secs(seconds.unsigned_abs()) + nanoseconds,
    }
}

/// What a mode says the file is.
fn kind(mode: sys::mode_t) -> Kind {
    match mode & sys::S_IFMT {
        sys::S_IFDIR => Kind::Dir,
        sys::S_IFREG => Kind::File,
        sys::S_IFLNK => Kind::Link,
        _ => Kind::Other,
    }
}

impl More<'_> {
    pub fn stat(&self) -> io::Result<Stat> {
        let told = self.directory.stat_of(self.name)?;
        // the two fields are narrower where the kernel is not Linux
        #[cfg(target_os = "linux")]
        let (device, mode) = (told.st_dev, told.st_mode);
        #[cfg(target_os = "macos")]
        let (device, mode) = (told.st_dev as u64, u32::from(told.st_mode));
        Ok(Stat {
            kind: kind(told.st_mode),
            size: told.st_size as u64,
            modified: Some(instant(told.st_mtime, told.st_mtime_nsec)),
            changed: Some(instant(told.st_ctime, told.st_ctime_nsec)),
            file: Some(told.st_ino),
            device: Some(device),
            permissions: Some(mode & 0o7777),
        })
    }
}

/// A directory stream, closed with its descriptor when dropped.
struct Stream(*mut sys::DIR);

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the stream is open and owned by this value
        unsafe { sys::closedir(self.0) };
    }
}

impl Dir {
    pub fn open(path: &Path) -> io::Result<Dir> {
        let mut options = File::options();
        options.read(true).custom_flags(sys::O_DIRECTORY);
        options.open(path).map(Dir)
    }

    /// The directory `name` in this one opened with `flags` besides those
    /// every directory is opened with.
    fn open_at(&self, name: &CStr, flags: sys::c_int) -> io::Result<File> {
        let flags = sys::O_RDONLY | sys::O_DIRECTORY | sys::O_CLOEXEC | flags;
        // SAFETY: the descriptor is open for the duration of the borrow
        // and the name ends in NUL
        let fd = unsafe { sys::openat(self.0.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the descriptor was just opened and is owned by nothing
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub fn open_child(&self, name: &OsStr) -> io::Result<Option<Dir>> {
        let name = CString::new(name.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in a name"))?;
        match self.open_at(&name, sys::O_NOFOLLOW) {
            Ok(directory) => Ok(Some(Dir(directory))),
            // a link in the way is answered with ELOOP
            Err(error) if matches!(error.raw_os_error(), Some(ENOENT | ENOTDIR | ELOOP)) => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// What the file system keeps of the entry `name`, a link itself.
    fn stat_of(&self, name: &CStr) -> io::Result<sys::stat> {
        let mut told = std::mem::MaybeUninit::<sys::stat>::uninit();
        // SAFETY: the descriptor is open, the name ends in NUL and the
        // call writes one structure where it succeeds
        let failed = unsafe {
            sys::fstatat(
                self.0.as_raw_fd(),
                name.as_ptr(),
                told.as_mut_ptr(),
                sys::AT_SYMLINK_NOFOLLOW,
            )
        };
        if failed != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call succeeded and filled the structure
        Ok(unsafe { told.assume_init() })
    }

    /// What the entry `name` is, asked of the file system where the
    /// directory does not tell.
    fn kind_of(&self, name: &CStr) -> io::Result<Kind> {
        Ok(kind(self.stat_of(name)?.st_mode))
    }

    pub fn each(&self, each: &mut dyn FnMut(&OsStr, Kind, More<'_>)) -> io::Result<()> {
        // a stream takes its descriptor with it and reads on from where
        // the descriptor was read to: each walk has one of its own
        let fresh = self.open_at(c".", 0)?.into_raw_fd();
        // SAFETY: the descriptor is open and is the stream's from here on
        let stream = unsafe { sys::fdopendir(fresh) };
        if stream.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: the stream was not made, and the descriptor is
            // still this function's to close
            unsafe { sys::close(fresh) };
            return Err(error);
        }
        let stream = Stream(stream);
        loop {
            sys::clear_errno();
            // SAFETY: the stream is open and read by this thread alone
            let entry = unsafe { sys::readdir(stream.0) };
            if entry.is_null() {
                let error = io::Error::last_os_error();
                return match error.raw_os_error() {
                    Some(0) => Ok(()),
                    _ => Err(error),
                };
            }
            // SAFETY: the entry is valid until the stream is read again,
            // and its name ends in NUL
            let (name, kind) =
                unsafe { (CStr::from_ptr((*entry).d_name.as_ptr()), (*entry).d_type) };
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            let kind = match kind {
                DT_DIR => Kind::Dir,
                DT_REG => Kind::File,
                DT_LNK => Kind::Link,
                DT_UNKNOWN => match self.kind_of(name) {
                    Ok(kind) => kind,
                    // gone since it was listed
                    Err(error) if error.raw_os_error() == Some(ENOENT) => continue,
                    Err(error) => return Err(error),
                },
                _ => Kind::Other,
            };
            let more = More {
                directory: self,
                name,
            };
            each(OsStr::from_bytes(name.to_bytes()), kind, more);
        }
    }
}
