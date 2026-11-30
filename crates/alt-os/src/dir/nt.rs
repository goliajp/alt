//! The part of the native interface of Windows a directory is walked by,
//! declared by hand as the rest of the interface is.

use crate::win;
use core::ffi::c_void;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};

const STATUS_OBJECT_NAME_INVALID: i32 = 0xC000_0033u32 as i32;
const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;
const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003Au32 as i32;
const STATUS_NOT_A_DIRECTORY: i32 = 0xC000_0103u32 as i32;

const FILE_OPEN: u32 = 1;
const FILE_DIRECTORY_FILE: u32 = 0x1;
const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
const FILE_OPEN_FOR_BACKUP_INTENT: u32 = 0x4000;
const FILE_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// `UNICODE_STRING`: lengths in bytes
#[repr(C)]
pub struct UnicodeString {
    pub length: u16,
    pub maximum_length: u16,
    pub buffer: *const u16,
}

/// `OBJECT_ATTRIBUTES`
#[repr(C)]
pub struct ObjectAttributes {
    pub length: u32,
    pub root_directory: win::HANDLE,
    pub object_name: *const UnicodeString,
    pub attributes: u32,
    pub security_descriptor: *const c_void,
    pub security_quality_of_service: *const c_void,
}

/// `IO_STATUS_BLOCK`
#[repr(C)]
pub struct IoStatusBlock {
    pub status: usize,
    pub information: usize,
}

/// `FILE_ID_BOTH_DIR_INFO` up to the name, which follows it; the next
/// entry begins `next_entry_offset` bytes from the start of this one.
#[repr(C)]
pub struct Listed {
    pub next_entry_offset: u32,
    pub file_index: u32,
    pub creation_time: i64,
    pub last_access_time: i64,
    pub last_write_time: i64,
    pub change_time: i64,
    pub end_of_file: i64,
    pub allocation_size: i64,
    pub file_attributes: u32,
    pub file_name_length: u32,
    /// the tag of an entry that is a reparse point
    pub ea_size: u32,
    pub short_name_length: i8,
    pub short_name: [u16; 12],
    pub file_id: i64,
}

pub const NAME_AT: usize = size_of::<Listed>();

/// `FILE_BASIC_INFO`
#[repr(C)]
#[derive(Default)]
pub struct Basic {
    pub creation_time: i64,
    pub last_access_time: i64,
    pub last_write_time: i64,
    pub change_time: i64,
    pub file_attributes: u32,
}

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

/// Opens the directory `name` under the open directory `root`, itself
/// where it is a reparse point: to be told from a directory where it is
/// a link. `None` where nothing has the name or what has it is no
/// directory.
pub fn directory_under(root: win::HANDLE, name: &[u16]) -> io::Result<Option<OwnedHandle>> {
    let Ok(bytes) = u16::try_from(size_of_val(name)) else {
        return Ok(None);
    };
    let name = UnicodeString {
        length: bytes,
        maximum_length: bytes,
        buffer: name.as_ptr(),
    };
    let attributes = ObjectAttributes {
        length: size_of::<ObjectAttributes>() as u32,
        root_directory: root,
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
    // SAFETY: the caller has the root open through the call; the name,
    // the attributes and the two places written to outlive it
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
        | STATUS_NOT_A_DIRECTORY => Ok(None),
        // a status of the kind "success" is not negative
        answer if answer < 0 => {
            // SAFETY: the call takes a number and gives one
            let code = unsafe { RtlNtStatusToDosError(answer) };
            Err(io::Error::from_raw_os_error(code as i32))
        }
        // SAFETY: the call succeeded and opened the handle for its caller
        _ => Ok(Some(unsafe { OwnedHandle::from_raw_handle(handle) })),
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
        assert_eq!(size_of::<Basic>(), 40);
        assert_eq!(offset_of!(Basic, file_attributes), 32);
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
