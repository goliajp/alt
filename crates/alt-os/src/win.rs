//! The part of the Win32 interface this crate calls, declared by hand.
//!
//! Names follow the Windows headers. A value is the one the header of
//! the same name gives it; a structure has its size and the offsets of
//! its fields held by the tests below.

#![expect(
    non_snake_case,
    non_upper_case_globals,
    clippy::upper_case_acronyms,
    reason = "names are those of the Windows headers"
)]

use core::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;

pub type HANDLE = *mut c_void;
pub type BOOL = i32;

pub const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;

pub const ERROR_INVALID_FUNCTION: i32 = 1;
pub const ERROR_FILE_NOT_FOUND: i32 = 2;
pub const ERROR_NO_MORE_FILES: i32 = 18;
pub const ERROR_LOCK_VIOLATION: i32 = 33;
pub const ERROR_NOT_SUPPORTED: i32 = 50;
pub const ERROR_INVALID_PARAMETER: i32 = 87;
pub const ERROR_NOT_LOCKED: i32 = 158;
pub const ERROR_MORE_DATA: i32 = 234;

pub const DELETE: u32 = 0x0001_0000;
pub const SYNCHRONIZE: u32 = 0x0010_0000;
pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
pub const FILE_LIST_DIRECTORY: u32 = 0x1;
pub const FILE_READ_ATTRIBUTES: u32 = 0x80;

/// read, write and delete: what the standard library opens a file with
pub const FILE_SHARE_ALL: u32 = 0x7;

pub const CREATE_NEW: u32 = 1;
pub const OPEN_EXISTING: u32 = 3;

/// what `GetFileType` says of a file of a disk, and of nothing else
pub const FILE_TYPE_DISK: u32 = 1;

pub const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
pub const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
pub const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
pub const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
pub const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
pub const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
pub const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
pub const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;

/// the classes of `GetFileInformationByHandleEx` and
/// `SetFileInformationByHandle`
pub const FileBasicInfo: u32 = 0;
pub const FileRenameInfo: u32 = 3;
pub const FileAttributeTagInfo: u32 = 9;
pub const FileIdBothDirectoryInfo: u32 = 10;
pub const FileIdBothDirectoryRestartInfo: u32 = 11;
pub const FileIdInfo: u32 = 18;
pub const FileRenameInfoEx: u32 = 22;

#[repr(C)]
pub struct OVERLAPPED {
    pub Internal: usize,
    pub InternalHigh: usize,
    pub Offset: u32,
    pub OffsetHigh: u32,
    pub hEvent: HANDLE,
}

#[repr(C)]
pub struct SECURITY_ATTRIBUTES {
    pub nLength: u32,
    pub lpSecurityDescriptor: *mut c_void,
    pub bInheritHandle: BOOL,
}

#[repr(C)]
#[derive(Default)]
pub struct FILE_ATTRIBUTE_TAG_INFO {
    pub FileAttributes: u32,
    pub ReparseTag: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct FILE_ID_INFO {
    pub VolumeSerialNumber: u64,
    pub FileId: [u8; 16],
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct FILETIME {
    pub dwLowDateTime: u32,
    pub dwHighDateTime: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *const SECURITY_ATTRIBUTES,
        disposition: u32,
        flags: u32,
        template: HANDLE,
    ) -> HANDLE;
    pub fn CreateDirectoryW(name: *const u16, security: *const SECURITY_ATTRIBUTES) -> BOOL;
    pub fn LockFileEx(
        file: HANDLE,
        flags: u32,
        reserved: u32,
        length_low: u32,
        length_high: u32,
        at: *mut OVERLAPPED,
    ) -> BOOL;
    pub fn UnlockFileEx(
        file: HANDLE,
        reserved: u32,
        length_low: u32,
        length_high: u32,
        at: *mut OVERLAPPED,
    ) -> BOOL;
    pub fn SetFileInformationByHandle(
        file: HANDLE,
        class: u32,
        information: *const c_void,
        size: u32,
    ) -> BOOL;
    pub fn GetFileInformationByHandleEx(
        file: HANDLE,
        class: u32,
        information: *mut c_void,
        size: u32,
    ) -> BOOL;
    pub fn GetFileAttributesW(name: *const u16) -> u32;
    pub fn SetFileAttributesW(name: *const u16, attributes: u32) -> BOOL;
    pub fn FlushFileBuffers(file: HANDLE) -> BOOL;
    pub fn GetFileType(file: HANDLE) -> u32;
    pub fn CreateFileMappingW(
        file: HANDLE,
        security: *const SECURITY_ATTRIBUTES,
        protection: u32,
        size_high: u32,
        size_low: u32,
        name: *const u16,
    ) -> HANDLE;
    pub fn MapViewOfFile(
        mapping: HANDLE,
        access: u32,
        offset_high: u32,
        offset_low: u32,
        bytes: usize,
    ) -> *mut c_void;
    pub fn UnmapViewOfFile(address: *const c_void) -> BOOL;
    pub fn DeviceIoControl(
        device: HANDLE,
        code: u32,
        input: *const c_void,
        input_size: u32,
        output: *mut c_void,
        output_size: u32,
        returned: *mut u32,
        overlapped: *mut OVERLAPPED,
    ) -> BOOL;
    pub fn GetVolumeInformationByHandleW(
        file: HANDLE,
        volume_name: *mut u16,
        volume_name_size: u32,
        serial_number: *mut u32,
        longest_name: *mut u32,
        flags: *mut u32,
        file_system_name: *mut u16,
        file_system_name_size: u32,
    ) -> BOOL;
    pub fn GetDiskFreeSpaceExW(
        directory: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> BOOL;
    pub fn OpenProcess(access: u32, inherit: BOOL, id: u32) -> HANDLE;
    pub fn TerminateProcess(process: HANDLE, exit_code: u32) -> BOOL;
    pub fn WaitForSingleObject(handle: HANDLE, milliseconds: u32) -> u32;
    pub safe fn GetCurrentThread() -> HANDLE;
    pub fn GetThreadTimes(
        thread: HANDLE,
        created: *mut FILETIME,
        exited: *mut FILETIME,
        kernel: *mut FILETIME,
        user: *mut FILETIME,
    ) -> BOOL;
    pub fn GetEnvironmentStringsW() -> *mut u16;
    pub fn FreeEnvironmentStringsW(block: *mut u16) -> BOOL;
    pub fn LocalFree(block: *mut c_void) -> *mut c_void;
}

/// Whether `error` is the answer of a file system that has no such
/// operation as it was asked for, which asking again will not change.
///
/// A file system refuses what it does not have with one of several
/// statuses, and which one is its own choice; Win32 turns them into three
/// codes. `ERROR_INVALID_FUNCTION` (1) stands for "no such request to this
/// device" and "not implemented": a share so answers the flush of a
/// directory, FAT and exFAT the query of what blocks a file has.
/// `ERROR_NOT_SUPPORTED` (50) stands for "not supported", the answer a
/// redirector has for what its protocol cannot carry. And
/// `ERROR_INVALID_PARAMETER` (87) stands for an information class the
/// file system does not know: FAT, exFAT and a share of a Samba server so
/// answer the query of a file's identifier and the rename with flags.
///
/// The third is also what a call with a wrong argument gets, so this is
/// asked only of calls whose arguments are fixed and were taken by NTFS.
pub fn no_such_operation(error: &io::Error) -> bool {
    let codes = [
        ERROR_INVALID_FUNCTION,
        ERROR_NOT_SUPPORTED,
        ERROR_INVALID_PARAMETER,
    ];
    error
        .raw_os_error()
        .is_some_and(|code| codes.contains(&code))
}

/// `FILE_FS_DEVICE_INFORMATION`
#[repr(C)]
#[derive(Default)]
struct DeviceInformation {
    device_type: u32,
    characteristics: u32,
}

const FileFsDeviceInformation: u32 = 4;
const FILE_REMOTE_DEVICE: u32 = 0x10;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryVolumeInformationFile(
        file: HANDLE,
        status: *mut [usize; 2],
        information: *mut c_void,
        length: u32,
        class: u32,
    ) -> i32;
    fn RtlNtStatusToDosError(status: i32) -> u32;
}

/// Whether the volume `file` is on is one of another machine, reached
/// over a network, whatever file system it says it is.
pub fn remote(file: HANDLE) -> io::Result<bool> {
    let mut told = DeviceInformation::default();
    let mut status = [0usize; 2];
    // SAFETY: the caller has the handle open through the call, which
    // writes one structure of the size given and the status block
    let answer = unsafe {
        NtQueryVolumeInformationFile(
            file,
            &mut status,
            (&raw mut told).cast(),
            size_of_val(&told) as u32,
            FileFsDeviceInformation,
        )
    };
    if answer < 0 {
        // SAFETY: the call takes a number and gives one
        let code = unsafe { RtlNtStatusToDosError(answer) };
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok(told.characteristics & FILE_REMOTE_DEVICE != 0)
}

/// The error of the call that just answered zero.
pub fn checked(answer: BOOL) -> io::Result<()> {
    if answer == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A handle the caller owns from here on, or the error of the call that
/// was to open it and answered `INVALID_HANDLE_VALUE` or null.
pub fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call that returned the handle opened it for its caller,
    // who hands it on to this value alone
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

const BACKSLASH: u16 = b'\\' as u16;

/// `path` as the calls of this interface take it: absolute, in UTF-16,
/// behind the prefix that lifts the limit of 260 characters, and ended by
/// a NUL.
///
/// It is made absolute the way every Win32 program has a path made so,
/// which also takes the dots and spaces off the end of its last name and
/// reads a name that is a device's as the device: the file reached is the
/// one the standard library reaches by the same path.
pub fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let absolute = std::path::absolute(path)?;
    let units: Vec<u16> = absolute.as_os_str().encode_wide().collect();
    if units.contains(&0) {
        let nul = "a path with a NUL in it";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, nul));
    }
    let begins = |with: &str| units.starts_with(&with.encode_utf16().collect::<Vec<_>>());
    let (prefix, rest) = if begins(r"\\?\") || begins(r"\\.\") {
        ("", &units[..])
    } else if units.starts_with(&[BACKSLASH; 2]) {
        (r"\\?\UNC\", &units[2..])
    } else {
        (r"\\?\", &units[..])
    };
    Ok(prefix
        .encode_utf16()
        .chain(rest.iter().copied())
        .chain([0])
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn structures_are_laid_out_as_the_headers_lay_them_out() {
        assert_eq!(size_of::<OVERLAPPED>(), 32);
        assert_eq!(offset_of!(OVERLAPPED, Offset), 16);
        assert_eq!(offset_of!(OVERLAPPED, OffsetHigh), 20);
        assert_eq!(offset_of!(OVERLAPPED, hEvent), 24);
        assert_eq!(size_of::<SECURITY_ATTRIBUTES>(), 24);
        assert_eq!(offset_of!(SECURITY_ATTRIBUTES, lpSecurityDescriptor), 8);
        assert_eq!(offset_of!(SECURITY_ATTRIBUTES, bInheritHandle), 16);
        assert_eq!(size_of::<FILE_ATTRIBUTE_TAG_INFO>(), 8);
        assert_eq!(size_of::<FILE_ID_INFO>(), 24);
        assert_eq!(offset_of!(FILE_ID_INFO, FileId), 8);
        assert_eq!(size_of::<FILETIME>(), 8);
        assert_eq!(size_of::<DeviceInformation>(), 8);
        assert_eq!(offset_of!(DeviceInformation, characteristics), 4);
    }

    fn shown(path: &str) -> String {
        let wide = wide(Path::new(path)).unwrap();
        assert_eq!(wide.last(), Some(&0));
        String::from_utf16(&wide[..wide.len() - 1]).unwrap()
    }

    #[test]
    fn a_path_is_made_absolute_and_put_behind_the_long_path_prefix() {
        assert_eq!(shown(r"C:\a\b"), r"\\?\C:\a\b");
        assert_eq!(shown(r"C:/a/./b/../c"), r"\\?\C:\a\c");
        assert_eq!(shown(r"\\server\share\a"), r"\\?\UNC\server\share\a");
        assert_eq!(shown(r"\\?\C:\a\b."), r"\\?\C:\a\b.");
        let here = std::env::current_dir().unwrap();
        let relative = shown("some/file");
        assert_eq!(relative, format!(r"\\?\{}\some\file", here.display()));
        let long = format!(r"C:\{}\{}", "d".repeat(200), "f".repeat(200));
        assert_eq!(shown(&long), format!(r"\\?\{long}"));
    }

    #[test]
    fn the_end_of_a_name_and_the_name_of_a_device_are_read_as_win32_reads_them() {
        assert_eq!(shown(r"C:\a\dot."), r"\\?\C:\a\dot");
        assert_eq!(shown(r"C:\a\space "), r"\\?\C:\a\space");
        assert_eq!(shown(r"C:\a\NUL"), r"\\.\NUL");
        assert_eq!(shown(r"C:\a\nul.txt"), r"\\?\C:\a\nul.txt");
    }

    #[test]
    fn a_file_system_says_in_three_ways_that_it_has_no_such_operation() {
        for code in [1, 50, 87] {
            assert!(no_such_operation(&io::Error::from_raw_os_error(code)));
        }
        // not there, refused, shared, a failing disk, and no code at all
        for code in [2, 5, 32, 1117] {
            assert!(!no_such_operation(&io::Error::from_raw_os_error(code)));
        }
        assert!(!no_such_operation(&io::Error::other("none")));
    }

    #[test]
    fn a_disk_of_this_machine_is_not_remote() {
        use std::os::windows::io::AsRawHandle;
        let file = crate::temp::tempfile().unwrap();
        assert!(!remote(file.as_raw_handle()).unwrap());
    }

    #[test]
    fn a_path_with_a_nul_in_it_is_refused() {
        let error = wide(Path::new("a\0b")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}
