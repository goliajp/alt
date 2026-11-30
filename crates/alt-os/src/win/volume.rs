//! What kind of volume an open file is on, asked of the native interface.

use super::HANDLE;
use core::ffi::c_void;
use std::io;

/// `FILE_FS_DEVICE_INFORMATION`
#[repr(C)]
#[derive(Default)]
struct DeviceInformation {
    device_type: u32,
    characteristics: u32,
}

const FILE_FS_DEVICE_INFORMATION: u32 = 4;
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
            FILE_FS_DEVICE_INFORMATION,
        )
    };
    if answer < 0 {
        // SAFETY: the call takes a number and gives one
        let code = unsafe { RtlNtStatusToDosError(answer) };
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok(told.characteristics & FILE_REMOTE_DEVICE != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_told_of_a_device_is_laid_out_as_the_header_lays_it_out() {
        assert_eq!(size_of::<DeviceInformation>(), 8);
        assert_eq!(std::mem::offset_of!(DeviceInformation, characteristics), 4);
    }

    #[test]
    fn a_disk_of_this_machine_is_not_remote() {
        use std::os::windows::io::AsRawHandle;
        let file = crate::temp::tempfile().unwrap();
        assert!(!remote(file.as_raw_handle()).unwrap());
    }
}
