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
    /// what the file system told of the entry, where it was asked for
    /// the listing already
    told: Option<sys::stat>,
}

/// The instant so many seconds and nanoseconds after the epoch, or before
/// it. A file system may tell nanoseconds that are none of a second, less
/// than nothing or a second and more, which are counted into the seconds;
/// `None` for what no instant stands for.
fn instant(seconds: i64, nanoseconds: i64) -> Option<SystemTime> {
    const SECOND: i64 = 1_000_000_000;
    let seconds = seconds.checked_add(nanoseconds.div_euclid(SECOND))?;
    let part = Duration::from_nanos(nanoseconds.rem_euclid(SECOND) as u64);
    let whole = Duration::from_secs(seconds.unsigned_abs());
    match seconds >= 0 {
        true => UNIX_EPOCH.checked_add(whole)?.checked_add(part),
        false => UNIX_EPOCH.checked_sub(whole)?.checked_add(part),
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
        let asked;
        let told = match &self.told {
            Some(told) => told,
            None => {
                asked = self.directory.stat_of(self.name)?;
                &asked
            }
        };
        // the two fields are narrower where the kernel is not Linux
        #[cfg(target_os = "linux")]
        let (device, mode) = (told.st_dev, told.st_mode);
        #[cfg(target_os = "macos")]
        let (device, mode) = (told.st_dev as u64, u32::from(told.st_mode));
        Ok(Stat {
            kind: kind(told.st_mode),
            size: told.st_size as u64,
            modified: instant(told.st_mtime, told.st_mtime_nsec),
            changed: instant(told.st_ctime, told.st_ctime_nsec),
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
        #[cfg(test)]
        tests::ASKED.with(|asked| asked.set(asked.get() + 1));
        // SAFETY: the call succeeded and filled the structure
        Ok(unsafe { told.assume_init() })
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
            #[cfg(test)]
            let kind = tests::listed_as(kind);
            // a file system that does not tell what its entries are is
            // asked, and what it answers is kept for who asks for more
            let told = match kind {
                DT_UNKNOWN => match self.stat_of(name) {
                    Ok(told) => Some(told),
                    // gone since it was listed
                    Err(error) if error.raw_os_error() == Some(ENOENT) => continue,
                    Err(error) => return Err(error),
                },
                _ => None,
            };
            let kind = match (kind, &told) {
                (_, Some(told)) => self::kind(told.st_mode),
                (DT_DIR, _) => Kind::Dir,
                (DT_REG, _) => Kind::File,
                (DT_LNK, _) => Kind::Link,
                _ => Kind::Other,
            };
            let more = More {
                directory: self,
                name,
                told,
            };
            each(OsStr::from_bytes(name.to_bytes()), kind, more);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// how often this thread asked the file system about an entry
        pub(super) static ASKED: Cell<usize> = const { Cell::new(0) };
        /// whether listings on this thread are read as those of a file
        /// system that does not tell what its entries are
        static UNTOLD: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn listed_as(kind: u8) -> u8 {
        if UNTOLD.get() { DT_UNKNOWN } else { kind }
    }

    /// The kinds a listing of a directory with a file, a directory and a
    /// link tells and what each entry tells of itself, with how often
    /// the file system was asked about an entry meanwhile.
    fn walked() -> (Vec<(Kind, Kind, u64)>, usize) {
        let root = crate::temp::tempdir().unwrap();
        std::fs::write(root.path().join("file"), b"12345").unwrap();
        std::fs::create_dir(root.path().join("sub")).unwrap();
        std::os::unix::fs::symlink("file", root.path().join("link")).unwrap();
        let mut found = Vec::new();
        ASKED.set(0);
        let directory = Dir::open(root.path()).unwrap();
        let mut each = |name: &OsStr, kind: Kind, more: More<'_>| {
            let told = more.stat().unwrap();
            found.push((name.to_owned(), kind, told.kind, told.size));
        };
        directory.each(&mut each).unwrap();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let found = found
            .into_iter()
            .map(|(_, listed, told, size)| (listed, told, size));
        (found.collect(), ASKED.get())
    }

    #[test]
    fn a_time_is_the_instant_its_seconds_and_nanoseconds_come_to() {
        let after = |seconds, nanoseconds| UNIX_EPOCH + Duration::new(seconds, nanoseconds);
        let before = |seconds, nanoseconds| UNIX_EPOCH - Duration::new(seconds, nanoseconds);
        assert_eq!(instant(0, 0), Some(UNIX_EPOCH));
        assert_eq!(instant(5, 7), Some(after(5, 7)));
        // before the epoch the nanoseconds still count forward
        assert_eq!(instant(-1, 500_000_000), Some(before(0, 500_000_000)));
        assert_eq!(instant(-2, 1), Some(before(1, 999_999_999)));
        // and what is no part of a second is carried into the seconds
        assert_eq!(instant(0, -500_000_000), Some(before(0, 500_000_000)));
        assert_eq!(instant(-1, -1), Some(before(1, 1)));
        assert_eq!(instant(5, 1_500_000_000), Some(after(6, 500_000_000)));
        assert_eq!(instant(5, -1), Some(after(4, 999_999_999)));
        // what a file system holds of a time may be anything
        assert_eq!(instant(i64::MAX, i64::MAX), None);
        assert_eq!(instant(i64::MIN, i64::MIN), None);
        let last = instant(i64::MAX, 999_999_999).unwrap();
        assert_eq!(
            last.duration_since(UNIX_EPOCH).unwrap().as_secs(),
            i64::MAX as u64
        );
        assert!(instant(i64::MIN, 0).unwrap() < UNIX_EPOCH);
    }

    #[test]
    fn an_entry_is_asked_about_once_where_the_listing_does_not_tell_its_kind() {
        let (told, asked) = walked();
        assert_eq!(told[0], (Kind::File, Kind::File, 5));
        assert_eq!((told[1].0, told[1].1), (Kind::Link, Kind::Link));
        assert_eq!((told[2].0, told[2].1), (Kind::Dir, Kind::Dir));
        assert_eq!(asked, 3);
        UNTOLD.set(true);
        let (untold, asked) = walked();
        UNTOLD.set(false);
        assert_eq!(untold, told);
        assert_eq!(asked, 3);
    }
}
