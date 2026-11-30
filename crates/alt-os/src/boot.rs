//! Which boot of the machine the process runs in.
//!
//! What a process wrote and did not sync is in the kernel's cache until
//! the machine goes down, and may be gone or cut short after. Whoever
//! keeps a note that a file was whole compares the boot it was noted in
//! with the running one.

use std::sync::OnceLock;

/// The identity the kernel gave the running boot: sixteen bytes that no
/// other boot has. `None` where the kernel tells none. On Windows they
/// are made of the instant the machine was started at, and no other boot
/// of the same machine has them.
pub fn id() -> Option<[u8; 16]> {
    static ID: OnceLock<Option<[u8; 16]>> = OnceLock::new();
    *ID.get_or_init(|| parse(&told()?))
}

/// A UUID as the kernel writes it: 32 hexadecimal digits in groups set
/// apart by `-`, then what ends the text.
fn parse(text: &[u8]) -> Option<[u8; 16]> {
    let mut digits = text
        .iter()
        .take_while(|b| b.is_ascii_hexdigit() || **b == b'-')
        .filter(|b| **b != b'-')
        .map(|b| (*b as char).to_digit(16).unwrap() as u8);
    let mut id = [0; 16];
    for byte in &mut id {
        *byte = digits.next()? << 4 | digits.next()?;
    }
    digits.next().is_none().then_some(id)
}

#[cfg(target_os = "linux")]
fn told() -> Option<Vec<u8>> {
    std::fs::read("/proc/sys/kernel/random/boot_id").ok()
}

#[cfg(target_os = "macos")]
fn told() -> Option<Vec<u8>> {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *mut c_void,
            newlen: usize,
        ) -> c_int;
    }
    let mut text = [0u8; 64];
    let mut len = text.len();
    // SAFETY: the name is NUL-terminated, `text` is valid for writes of
    // `len` bytes, and the kernel sets `len` to what it wrote; nothing
    // new is given
    let rc = unsafe {
        sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            text.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0).then(|| text[..len].to_vec())
}

/// Windows gives a boot no identity of its own. The instant the machine
/// was started at is told with the same error as the clock had then, and
/// the two are moved together whenever the clock is set: their difference
/// is one number for as long as the machine runs. A machine that is shut
/// down to be started fast has its kernel put to sleep and woken, with
/// the volumes flushed before, and tells the same instant after.
#[cfg(windows)]
fn told() -> Option<Vec<u8>> {
    /// `SYSTEM_TIMEOFDAY_INFORMATION`
    #[repr(C)]
    #[derive(Default)]
    struct TimeOfDay {
        boot_time: i64,
        current_time: i64,
        time_zone_bias: i64,
        time_zone_id: u32,
        reserved: u32,
        boot_time_bias: u64,
        sleep_time_bias: u64,
    }
    const _: () = assert!(size_of::<TimeOfDay>() == 48);
    const _: () = assert!(std::mem::offset_of!(TimeOfDay, boot_time_bias) == 32);
    const SYSTEM_TIME_OF_DAY_INFORMATION: u32 = 3;
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(
            class: u32,
            information: *mut core::ffi::c_void,
            length: u32,
            returned: *mut u32,
        ) -> i32;
    }
    let mut told = TimeOfDay::default();
    let length = size_of_val(&told) as u32;
    // SAFETY: the call writes at most `length` bytes of the structure of
    // this class to `told`, which is that long
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_TIME_OF_DAY_INFORMATION,
            (&raw mut told).cast(),
            length,
            std::ptr::null_mut(),
        )
    };
    let started = told.boot_time.wrapping_sub(told.boot_time_bias as i64);
    // a status of the kind "success" is not negative
    (status >= 0).then(|| format!("{started:016x}77696e2d626f6f74").into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uuid_reads_as_its_sixteen_bytes_and_nothing_else_does() {
        let id = parse(b"01234567-89ab-cdef-0123-456789ABCDEF\n").unwrap();
        assert_eq!(id[..4], [0x01, 0x23, 0x45, 0x67]);
        assert_eq!(id[12..], [0x89, 0xab, 0xcd, 0xef]);
        assert_eq!(parse(b"0123456789abcdef0123456789abcdef\0"), Some(id));
        for other in [&b""[..], b"0123", b"01234567-89ab-cdef-0123-456789abcdef0"] {
            assert_eq!(parse(other), None);
        }
    }

    #[test]
    fn the_running_boot_has_one_identity() {
        let id = id().expect("this kernel tells its boot");
        assert_eq!(super::id(), Some(id));
        assert_ne!(id, [0; 16]);
    }
}
