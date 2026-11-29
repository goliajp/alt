use super::Kind;
use crate::win;
use core::ffi::c_void;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;

const STATUS_OBJECT_NAME_INVALID: i32 = 0xC000_0033u32 as i32;
const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;
const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003Au32 as i32;
const STATUS_NOT_A_DIRECTORY: i32 = 0xC000_0103u32 as i32;

const FILE_OPEN: u32 = 1;
const FILE_DIRECTORY_FILE: u32 = 0x1;
const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
const FILE_OPEN_FOR_BACKUP_INTENT: u32 = 0x4000;
const FILE_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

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

/// `UNICODE_STRING`: lengths in bytes
#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

/// `OBJECT_ATTRIBUTES`
#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root_directory: win::HANDLE,
    object_name: *const UnicodeString,
    attributes: u32,
    security_descriptor: *const c_void,
    security_quality_of_service: *const c_void,
}

/// `IO_STATUS_BLOCK`
#[repr(C)]
struct IoStatusBlock {
    status: usize,
    information: usize,
}

/// `FILE_ID_BOTH_DIR_INFO` up to the name, which follows it; the next
/// entry begins `next_entry_offset` bytes from the start of this one.
#[repr(C)]
struct Listed {
    next_entry_offset: u32,
    file_index: u32,
    creation_time: i64,
    last_access_time: i64,
    last_write_time: i64,
    change_time: i64,
    end_of_file: i64,
    allocation_size: i64,
    file_attributes: u32,
    file_name_length: u32,
    /// the tag of an entry that is a reparse point
    ea_size: u32,
    short_name_length: i8,
    short_name: [u16; 12],
    file_id: i64,
}

const NAME_AT: usize = size_of::<Listed>();

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtCreateFile(
        handle: *mut win::HANDLE,
        access: u32,
        attributes: *const ObjectAttributes,
        status: *mut IoStatusBlock,
        allocation_size: *const i64,
        file_attributes: u32,
        share: u32,
        disposition: u32,
        options: u32,
        ea_buffer: *const c_void,
        ea_length: u32,
    ) -> i32;
    fn RtlNtStatusToDosError(status: i32) -> u32;
}

#[derive(Debug)]
pub struct Dir(OwnedHandle);

impl Dir {
    fn told(&self) -> io::Result<win::FILE_ATTRIBUTE_TAG_INFO> {
        let mut told = win::FILE_ATTRIBUTE_TAG_INFO::default();
        let size = size_of_val(&told) as u32;
        // SAFETY: the handle is open, and the call writes one structure
        // of the size given
        win::checked(unsafe {
            win::GetFileInformationByHandleEx(
                self.0.as_raw_handle(),
                win::FileAttributeTagInfo,
                (&raw mut told).cast(),
                size,
            )
        })?;
        Ok(told)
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
        let directory = Dir(win::owned(handle)?);
        // a file is opened by the same call
        if directory.told()?.FileAttributes & win::FILE_ATTRIBUTE_DIRECTORY == 0 {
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
            root_directory: self.0.as_raw_handle(),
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
            NtCreateFile(
                &mut handle,
                win::FILE_LIST_DIRECTORY | win::FILE_READ_ATTRIBUTES | win::SYNCHRONIZE,
                &attributes,
                &mut status,
                std::ptr::null(),
                0,
                win::FILE_SHARE_ALL,
                FILE_OPEN,
                // a reparse point is opened itself, to be told from a
                // directory where it is a link
                FILE_DIRECTORY_FILE
                    | FILE_SYNCHRONOUS_IO_NONALERT
                    | FILE_OPEN_FOR_BACKUP_INTENT
                    | FILE_OPEN_REPARSE_POINT,
                std::ptr::null(),
                0,
            )
        };
        match answer {
            STATUS_OBJECT_NAME_NOT_FOUND
            | STATUS_OBJECT_PATH_NOT_FOUND
            | STATUS_OBJECT_NAME_INVALID
            | STATUS_NOT_A_DIRECTORY => return Ok(None),
            // a status of the kind "success" is not negative
            answer if answer < 0 => {
                // SAFETY: the call takes a number and gives one
                let code = unsafe { RtlNtStatusToDosError(answer) };
                return Err(io::Error::from_raw_os_error(code as i32));
            }
            _ => {}
        }
        // SAFETY: the call succeeded and opened the handle for its caller
        let child = Dir(unsafe { OwnedHandle::from_raw_handle(handle) });
        let told = child.told()?;
        Ok((!link(told.FileAttributes, told.ReparseTag)).then_some(child))
    }

    pub fn each(&self, each: &mut dyn FnMut(&OsStr, Kind)) -> io::Result<()> {
        // aligned for the entries, which hold 64-bit numbers
        let mut block = vec![0u64; (64 << 10) / 8];
        let size = size_of_val(&block[..]) as u32;
        let mut class = win::FileIdBothDirectoryRestartInfo;
        loop {
            // SAFETY: the handle is open, and the call writes at most
            // `size` bytes to the block, which is that long
            let filled = win::checked(unsafe {
                win::GetFileInformationByHandleEx(
                    self.0.as_raw_handle(),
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
                    let name = (&raw const *entry).cast::<u8>().add(NAME_AT).cast::<u16>();
                    let units = entry.file_name_length as usize / 2;
                    (entry, std::slice::from_raw_parts(name, units))
                };
                let dots = [u16::from(b'.'); 2];
                if name != &dots[..1] && name != &dots[..] {
                    each(&OsString::from_wide(name), kind(entry));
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
    use std::mem::offset_of;

    #[test]
    fn structures_are_laid_out_as_the_headers_lay_them_out() {
        assert_eq!(size_of::<UnicodeString>(), 16);
        assert_eq!(offset_of!(UnicodeString, buffer), 8);
        assert_eq!(size_of::<ObjectAttributes>(), 48);
        assert_eq!(offset_of!(ObjectAttributes, root_directory), 8);
        assert_eq!(offset_of!(ObjectAttributes, object_name), 16);
        assert_eq!(offset_of!(ObjectAttributes, attributes), 24);
        assert_eq!(offset_of!(ObjectAttributes, security_descriptor), 32);
        assert_eq!(size_of::<IoStatusBlock>(), 16);
        assert_eq!(offset_of!(Listed, end_of_file), 40);
        assert_eq!(offset_of!(Listed, file_attributes), 56);
        assert_eq!(offset_of!(Listed, file_name_length), 60);
        assert_eq!(offset_of!(Listed, ea_size), 64);
        assert_eq!(offset_of!(Listed, short_name_length), 68);
        assert_eq!(offset_of!(Listed, short_name), 70);
        assert_eq!(offset_of!(Listed, file_id), 96);
        // FileName, at 104
        assert_eq!(NAME_AT, 104);
    }
}
