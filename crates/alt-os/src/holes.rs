//! Where a file holds data and where it has holes.
//!
//! A file made longer without being written to, or one whose blocks never
//! reached the disk, has stretches the file system keeps no blocks for.
//! They read as zeros, and the file system tells where they are without
//! anyone reading them.

use std::{fs::File, io};

/// The first stretch of `file` at or after byte `from` that holds data:
/// where it starts and where the hole after it does, which is the end of
/// the file where no hole follows. `None` when nothing but a hole lies
/// between `from` and the end of the file.
///
/// A file system that does not tell holes from data is taken to hold data
/// all through. On Windows only a file marked by [`allow`] has holes: any
/// other holds blocks for all its length, and what was never written of it
/// is told as data. And only NTFS on a disk of this machine is believed
/// about where the holes are: ReFS was seen to leave out what was written
/// to the beginning of such a file and is not flushed yet, and a share
/// says it is NTFS whatever the server keeps its files on. So a file on
/// a share, on ReFS or on a file system nothing is known of is data all
/// through.
///
/// The place at which the descriptor is read next is left wherever the
/// search ended.
pub fn data_from(file: &File, from: u64) -> io::Result<Option<(u64, u64)>> {
    os::data_from(file, from)
}

/// Has the file system keep no blocks for what is never written of
/// `file` from here on. Linux and macOS keep none for any file, and
/// nothing is done there; Windows keeps them unless the file is marked,
/// which this does.
pub fn allow(file: &File) -> io::Result<()> {
    os::allow(file)
}

#[cfg(unix)]
mod os {
    use crate::sys;
    use std::{fs::File, io, os::fd::AsRawFd};

    fn seek(file: &File, at: u64, origin: sys::c_int) -> io::Result<u64> {
        let Ok(at) = i64::try_from(at) else {
            return Err(io::Error::from_raw_os_error(sys::ENXIO));
        };
        // SAFETY: the descriptor is open for the duration of the borrow, and
        // lseek reads no memory
        let found = unsafe { sys::lseek(file.as_raw_fd(), at, origin) };
        match u64::try_from(found) {
            Ok(found) => Ok(found),
            Err(_) => Err(io::Error::last_os_error()),
        }
    }

    pub fn data_from(file: &File, from: u64) -> io::Result<Option<(u64, u64)>> {
        let untold = [sys::EINVAL, sys::ENOTSUP, sys::ENOTTY];
        let start = match seek(file, from, sys::SEEK_DATA) {
            Ok(start) => start,
            Err(e) if e.raw_os_error() == Some(sys::ENXIO) => return Ok(None),
            Err(e) if e.raw_os_error().is_some_and(|code| untold.contains(&code)) => {
                let len = file.metadata()?.len();
                return Ok((from < len).then_some((from, len)));
            }
            Err(e) => return Err(e),
        };
        Ok(Some((start, seek(file, start, sys::SEEK_HOLE)?)))
    }

    pub fn allow(_file: &File) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
mod os {
    use crate::win;
    use std::os::windows::io::AsRawHandle;
    use std::{fs::File, io};

    const FSCTL_SET_SPARSE: u32 = 0x0009_00C4;
    const FSCTL_QUERY_ALLOCATED_RANGES: u32 = 0x0009_40CF;

    /// `FILE_ALLOCATED_RANGE_BUFFER`: a stretch of a file, asked about or
    /// told as one that holds blocks.
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Range {
        offset: i64,
        length: i64,
    }
    const _: () = assert!(size_of::<Range>() == 16);

    /// The first stretch the file system holds blocks for between `from`
    /// and `end`, cut to begin at `from`.
    fn first(file: &File, from: u64, end: u64) -> io::Result<Option<(u64, u64)>> {
        let asked = Range {
            offset: from as i64,
            length: (end - from) as i64,
        };
        let mut told = Range::default();
        let mut written = 0;
        // SAFETY: the handle is open for the duration of the borrow; the
        // call reads one range and writes at most one, each of the size
        // given, and how many bytes it wrote
        let answer = win::checked(unsafe {
            win::DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_QUERY_ALLOCATED_RANGES,
                (&raw const asked).cast(),
                size_of_val(&asked) as u32,
                (&raw mut told).cast(),
                size_of_val(&told) as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        });
        match answer {
            Ok(()) => {}
            // there are more stretches than the one there is room for
            Err(error) if error.raw_os_error() == Some(win::ERROR_MORE_DATA) => {}
            Err(error) => return Err(error),
        }
        if written == 0 {
            return Ok(None);
        }
        let start = (told.offset as u64).max(from);
        Ok(Some((start, (told.offset + told.length) as u64)))
    }

    /// Whether a file system of this name, on a disk of this machine or
    /// on one reached over a network, tells the blocks of what was
    /// written and has not reached the disk yet. NTFS gives a write its
    /// blocks when it is made. ReFS was seen not to tell the first block
    /// of a file that may have holes until the file was flushed, and of
    /// no other file system is anything known. What a share calls itself
    /// is the word of its server: Samba says NTFS of every file system.
    pub(super) fn tells_what_is_written(file_system: &[u16], remote: bool) -> bool {
        !remote && file_system == b"NTFS".map(u16::from)
    }

    /// Whether what the file system of `file` tells of its blocks is
    /// what the file holds.
    fn told_truly(file: &File) -> io::Result<bool> {
        let mut name = [0u16; 32];
        // SAFETY: the handle is open for the duration of the borrow; the
        // name is written to the room given, and nothing else is asked
        win::checked(unsafe {
            win::GetVolumeInformationByHandleW(
                file.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                name.as_mut_ptr(),
                name.len() as u32,
            )
        })?;
        let length = name.iter().position(|unit| *unit == 0);
        let name = &name[..length.unwrap_or(name.len())];
        Ok(tells_what_is_written(
            name,
            win::remote(file.as_raw_handle())?,
        ))
    }

    pub fn data_from(file: &File, from: u64) -> io::Result<Option<(u64, u64)>> {
        let len = file.metadata()?.len();
        if from >= len {
            return Ok(None);
        }
        let told = match first(file, from, len) {
            Ok(told) => told,
            Err(e) if win::no_such_operation(&e) => return Ok(Some((from, len))),
            Err(e) => return Err(e),
        };
        let mut end = told.map_or(from, |(_, end)| end);
        // stretches that touch are told one by one
        while told.is_some()
            && end < len
            && let Some((next, after)) = first(file, end, len)?
            && next == end
        {
            end = after;
        }
        let whole = (from, len);
        let found = told.map(|(start, _)| (start, end.min(len)));
        // a hole is one only where the file system is known to tell of
        // what was written a moment ago
        if found != Some(whole) && !told_truly(file)? {
            return Ok(Some(whole));
        }
        Ok(found)
    }

    pub fn allow(file: &File) -> io::Result<()> {
        let mut written = 0;
        // SAFETY: the handle is open for the duration of the borrow, and
        // the request takes and gives no data
        win::checked(unsafe {
            win::DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_SET_SPARSE,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut written,
                std::ptr::null_mut(),
            )
        })
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn only_a_file_system_known_to_tell_of_what_is_just_written_is_believed() {
        let named = |name: &str| name.encode_utf16().collect::<Vec<u16>>();
        assert!(super::os::tells_what_is_written(&named("NTFS"), false));
        for other in ["ReFS", "FAT32", "exFAT", "ntfs", "NTFS ", "", "CSVFS"] {
            assert!(
                !super::os::tells_what_is_written(&named(other), false),
                "{other}"
            );
        }
        // a share is not, whatever it says it is
        assert!(!super::os::tells_what_is_written(&named("NTFS"), true));
    }
}
