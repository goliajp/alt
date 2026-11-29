use super::nt::{self, IoStatusBlock, Listed, ObjectAttributes, UnicodeString};
use super::{Kind, Stat};
use crate::win;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The bit of a reparse tag that says what bears it stands for another
/// name: a symbolic link, a junction, a mount point.
const NAME_SURROGATE: u32 = 0x2000_0000;

/// Whether what has these attributes and this reparse tag is a link. A
/// reparse point of another kind, such as a placeholder of a file system
/// that brings its content from elsewhere, is the directory or the file
/// its attributes say.
fn link(attributes: u32, tag: u32) -> bool {
    attributes & win::FILE_ATTRIBUTE_REPARSE_POINT != 0 && tag & NAME_SURROGATE != 0
}

#[derive(Debug)]
pub struct Dir {
    handle: OwnedHandle,
    /// whether the file system numbers its files, once it was asked
    numbered: OnceLock<bool>,
}

/// What the listing held of an entry.
pub struct More<'a> {
    kind: Kind,
    size: i64,
    modified: i64,
    changed: i64,
    file: i64,
    listed: &'a Dir,
}

/// The instant of a time of Windows, which counts tenths of a microsecond
/// from the first day of 1601; `None` for a time that was not kept, and
/// for a count no instant stands for.
fn instant(ticks: i64) -> Option<SystemTime> {
    const EPOCH: i64 = 116_444_736_000_000_000;
    const SECOND: u64 = 10_000_000;
    if ticks == 0 {
        return None;
    }
    let since = ticks.abs_diff(EPOCH);
    let since = Duration::new(since / SECOND, (since % SECOND) as u32 * 100);
    match ticks >= EPOCH {
        true => UNIX_EPOCH.checked_add(since),
        false => UNIX_EPOCH.checked_sub(since),
    }
}

/// `FILE_INVALID_FILE_ID`: what stands where a file has no number that
/// fits the 64 bits of a listing.
const INVALID_FILE_ID: i64 = -1;

/// The number a listing holds for a file, where it holds one.
fn number(listed: i64) -> Option<u64> {
    (listed != 0 && listed != INVALID_FILE_ID).then_some(listed as u64)
}

impl More<'_> {
    pub fn stat(&self) -> io::Result<Stat> {
        Ok(Stat {
            kind: self.kind,
            size: self.size as u64,
            modified: instant(self.modified),
            changed: instant(self.changed),
            file: match number(self.file) {
                Some(number) if self.listed.numbered()? => Some(number),
                _ => None,
            },
            device: None,
            permissions: None,
        })
    }
}

impl Dir {
    fn of(handle: OwnedHandle) -> Dir {
        Dir {
            handle,
            numbered: OnceLock::new(),
        }
    }

    /// Whether the file system the directory is on numbers its files.
    /// FAT and exFAT put a number in a listing all the same, made of
    /// where the entry lies in its directory: it is another once the file
    /// is renamed, and is not the file's.
    fn numbered(&self) -> io::Result<bool> {
        if let Some(numbered) = self.numbered.get() {
            return Ok(*numbered);
        }
        let mut told = win::FILE_ID_INFO::default();
        // SAFETY: the handle is open, and the call writes one structure
        // of the size given
        let asked = win::checked(unsafe {
            win::GetFileInformationByHandleEx(
                self.handle.as_raw_handle(),
                win::FileIdInfo,
                (&raw mut told).cast(),
                size_of_val(&told) as u32,
            )
        });
        let numbered = match asked {
            Ok(()) => true,
            Err(error) if error.raw_os_error() == Some(win::ERROR_INVALID_PARAMETER) => false,
            Err(error) => return Err(error),
        };
        Ok(*self.numbered.get_or_init(|| numbered))
    }

    /// The attributes of the open directory, and its reparse tag where
    /// it is a reparse point.
    fn told(&self) -> io::Result<(u32, u32)> {
        let mut basic = nt::Basic::default();
        // SAFETY: the handle is open, and the call writes one structure
        // of the size given
        win::checked(unsafe {
            win::GetFileInformationByHandleEx(
                self.handle.as_raw_handle(),
                win::FileBasicInfo,
                (&raw mut basic).cast(),
                size_of_val(&basic) as u32,
            )
        })?;
        if basic.file_attributes & win::FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            return Ok((basic.file_attributes, 0));
        }
        // asked only of what has a tag: a file system without reparse
        // points (FAT) does not know the question
        let mut told = win::FILE_ATTRIBUTE_TAG_INFO::default();
        // SAFETY: as above
        win::checked(unsafe {
            win::GetFileInformationByHandleEx(
                self.handle.as_raw_handle(),
                win::FileAttributeTagInfo,
                (&raw mut told).cast(),
                size_of_val(&told) as u32,
            )
        })?;
        Ok((told.FileAttributes, told.ReparseTag))
    }

    pub fn open(path: &Path) -> io::Result<Dir> {
        let path = win::wide(path)?;
        // SAFETY: the name ends in NUL; no template and no security are given
        let handle = unsafe {
            win::CreateFileW(
                path.as_ptr(),
                win::FILE_LIST_DIRECTORY | win::FILE_READ_ATTRIBUTES | win::SYNCHRONIZE,
                win::FILE_SHARE_ALL,
                std::ptr::null(),
                win::OPEN_EXISTING,
                // without it a directory is not opened at all
                win::FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        let directory = Dir::of(win::owned(handle)?);
        // a file is opened by the same call
        if directory.told()?.0 & win::FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(directory)
    }

    pub fn open_child(&self, name: &OsStr) -> io::Result<Option<Dir>> {
        let name: Vec<u16> = name.encode_wide().collect();
        let Ok(bytes) = u16::try_from(size_of_val(&name[..])) else {
            return Ok(None);
        };
        let name = UnicodeString {
            length: bytes,
            maximum_length: bytes,
            buffer: name.as_ptr(),
        };
        let attributes = ObjectAttributes {
            length: size_of::<ObjectAttributes>() as u32,
            root_directory: self.handle.as_raw_handle(),
            object_name: &name,
            attributes: 0,
            security_descriptor: std::ptr::null(),
            security_quality_of_service: std::ptr::null(),
        };
        let mut handle = std::ptr::null_mut();
        let mut status = IoStatusBlock {
            status: 0,
            information: 0,
        };
        // SAFETY: the root is open for the duration of the borrow; the
        // name, the attributes and the two places written to outlive the
        // call
        let answer = unsafe {
            nt::NtCreateFile(
                &mut handle,
                win::FILE_LIST_DIRECTORY | win::FILE_READ_ATTRIBUTES | win::SYNCHRONIZE,
                &attributes,
                &mut status,
                std::ptr::null(),
                0,
                win::FILE_SHARE_ALL,
                nt::FILE_OPEN,
                // a reparse point is opened itself, to be told from a
                // directory where it is a link
                nt::FILE_DIRECTORY_FILE
                    | nt::FILE_SYNCHRONOUS_IO_NONALERT
                    | nt::FILE_OPEN_FOR_BACKUP_INTENT
                    | nt::FILE_OPEN_REPARSE_POINT,
                std::ptr::null(),
                0,
            )
        };
        match answer {
            nt::STATUS_OBJECT_NAME_NOT_FOUND
            | nt::STATUS_OBJECT_PATH_NOT_FOUND
            | nt::STATUS_OBJECT_NAME_INVALID
            | nt::STATUS_NOT_A_DIRECTORY => return Ok(None),
            // a status of the kind "success" is not negative
            answer if answer < 0 => {
                // SAFETY: the call takes a number and gives one
                let code = unsafe { nt::RtlNtStatusToDosError(answer) };
                return Err(io::Error::from_raw_os_error(code as i32));
            }
            _ => {}
        }
        // SAFETY: the call succeeded and opened the handle for its caller
        let child = Dir::of(unsafe { OwnedHandle::from_raw_handle(handle) });
        let (attributes, tag) = child.told()?;
        Ok((!link(attributes, tag)).then_some(child))
    }

    pub fn each(&self, each: &mut dyn FnMut(&OsStr, Kind, More<'_>)) -> io::Result<()> {
        // aligned for the entries, which hold 64-bit numbers
        let mut block = vec![0u64; (64 << 10) / 8];
        let size = size_of_val(&block[..]) as u32;
        let mut class = win::FileIdBothDirectoryRestartInfo;
        loop {
            // SAFETY: the handle is open, and the call writes at most
            // `size` bytes to the block, which is that long
            let filled = win::checked(unsafe {
                win::GetFileInformationByHandleEx(
                    self.handle.as_raw_handle(),
                    class,
                    block.as_mut_ptr().cast(),
                    size,
                )
            });
            match filled {
                Ok(()) => {}
                Err(error) if error.raw_os_error() == Some(win::ERROR_NO_MORE_FILES) => {
                    return Ok(());
                }
                // a directory with not even itself in it, as the root of
                // a volume may be, answers the first call so
                Err(error)
                    if class == win::FileIdBothDirectoryRestartInfo
                        && error.raw_os_error() == Some(win::ERROR_FILE_NOT_FOUND) =>
                {
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
            class = win::FileIdBothDirectoryInfo;
            let mut at = 0;
            loop {
                // SAFETY: the call filled the block with entries, each
                // aligned and whole, the first at its start and each
                // next one where the one before says
                let (entry, name) = unsafe {
                    let entry = &*block.as_ptr().cast::<u8>().add(at).cast::<Listed>();
                    let name = (&raw const *entry)
                        .cast::<u8>()
                        .add(nt::NAME_AT)
                        .cast::<u16>();
                    let units = entry.file_name_length as usize / 2;
                    (entry, std::slice::from_raw_parts(name, units))
                };
                let dots = [u16::from(b'.'); 2];
                if name != &dots[..1] && name != &dots[..] {
                    let kind = kind(entry);
                    let more = More {
                        kind,
                        size: entry.end_of_file,
                        modified: entry.last_write_time,
                        changed: entry.change_time,
                        file: entry.file_id,
                        listed: self,
                    };
                    each(&OsString::from_wide(name), kind, more);
                }
                if entry.next_entry_offset == 0 {
                    break;
                }
                at += entry.next_entry_offset as usize;
            }
        }
    }
}

fn kind(entry: &Listed) -> Kind {
    if link(entry.file_attributes, entry.ea_size) {
        return Kind::Link;
    }
    match entry.file_attributes & win::FILE_ATTRIBUTE_DIRECTORY {
        0 => Kind::File,
        _ => Kind::Dir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_holds_no_number_where_it_holds_nothing_or_what_stands_for_none() {
        assert_eq!(number(0), None);
        assert_eq!(number(-1), None);
        assert_eq!(number(0x0034_0000_0006_87F0), Some(0x0034_0000_0006_87F0));
        // of ReFS, with the highest bits set
        assert_eq!(number(0x3000_0000_0001_0702), Some(0x3000_0000_0001_0702));
        assert_eq!(number(i64::MIN), Some(1 << 63));
        assert_eq!(number(-2), Some(u64::MAX - 1));
    }

    #[test]
    fn a_time_of_windows_is_the_instant_its_count_comes_to() {
        const EPOCH: i64 = 116_444_736_000_000_000;
        assert_eq!(instant(0), None);
        assert_eq!(instant(EPOCH), Some(UNIX_EPOCH));
        let later = UNIX_EPOCH + Duration::new(1_000_000_000, 123_456_700);
        assert_eq!(instant(EPOCH + 10_000_000_001_234_567), Some(later));
        assert_eq!(
            instant(EPOCH - 5),
            Some(UNIX_EPOCH - Duration::from_nanos(500))
        );
        let first = UNIX_EPOCH - Duration::from_secs(11_644_473_600);
        assert_eq!(instant(1), Some(first + Duration::from_nanos(100)));
        // what a file system holds of a time may be anything
        for ticks in [i64::MAX, i64::MIN, -1] {
            let told = instant(ticks);
            let far = EPOCH.abs_diff(ticks) / 10_000_000;
            assert!(told.is_none_or(|told| told != UNIX_EPOCH), "{ticks} {far}");
        }
        let last = instant(i64::MAX).unwrap();
        let since = last.duration_since(UNIX_EPOCH).unwrap();
        assert_eq!(since.as_secs(), (i64::MAX - EPOCH) as u64 / 10_000_000);
    }
}
