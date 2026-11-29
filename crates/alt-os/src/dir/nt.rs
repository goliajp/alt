//! The part of the native interface of Windows a directory is walked by,
//! declared by hand as the rest of the interface is.

use crate::win;
use core::ffi::c_void;

pub const STATUS_OBJECT_NAME_INVALID: i32 = 0xC000_0033u32 as i32;
pub const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;
pub const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003Au32 as i32;
pub const STATUS_NOT_A_DIRECTORY: i32 = 0xC000_0103u32 as i32;

pub const FILE_OPEN: u32 = 1;
pub const FILE_DIRECTORY_FILE: u32 = 0x1;
pub const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
pub const FILE_OPEN_FOR_BACKUP_INTENT: u32 = 0x4000;
pub const FILE_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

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
    pub fn NtCreateFile(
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
    pub fn RtlNtStatusToDosError(status: i32) -> u32;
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
