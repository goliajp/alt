//! The zone a system of Windows is set to. Windows names its time zones
//! its own way and keeps rules for them that go back some twenty years
//! and tell whole minutes; the zone is the one of the zone database that
//! CLDR has stand for the time zone, read like any other.

use super::{Places, Zone, of_windows};

/// `SYSTEMTIME`
#[repr(C)]
#[derive(Clone, Copy)]
struct Date([u16; 8]);

/// `DYNAMIC_TIME_ZONE_INFORMATION`
#[repr(C)]
struct Told {
    /// the minutes local time is behind UTC by, before the two below
    bias: i32,
    standard_name: [u16; 32],
    standard_date: Date,
    /// what is added to the bias while standard time holds
    standard_bias: i32,
    daylight_name: [u16; 32],
    daylight_date: Date,
    /// and while summer time does
    daylight_bias: i32,
    /// the name of the key the registry keeps the time zone under
    key: [u16; 128],
    /// whether the system is set not to keep summer time
    fixed: u8,
}

/// What the call below returns while summer time holds.
const TIME_ZONE_ID_DAYLIGHT: u32 = 2;
const TIME_ZONE_ID_INVALID: u32 = u32::MAX;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDynamicTimeZoneInformation(told: *mut Told) -> u32;
}

/// The zone of a system set to the time zone of the key `key`, which is
/// `offset` seconds east of UTC now and keeps summer time or, set
/// `fixed`, does not.
fn set_to(key: &str, offset: i32, fixed: bool, places: &Places) -> Zone {
    let stands = || places.named(of_windows(key)?);
    let known = (!fixed).then(stands).flatten();
    known.unwrap_or_else(|| Zone {
        approximate: true,
        ..Zone::fixed(offset)
    })
}

impl Told {
    /// The seconds local time is east of UTC by, when the system
    /// answered `now` for which of its two times holds.
    fn east(&self, now: u32) -> i32 {
        let added = match now {
            TIME_ZONE_ID_DAYLIGHT if self.fixed == 0 => self.daylight_bias,
            _ => self.standard_bias,
        };
        self.bias.saturating_add(added).saturating_mul(-60)
    }
}

/// The zone the system is set to.
pub(super) fn system(places: &Places) -> Zone {
    // SAFETY: the structure is one of numbers, for which all zeros are
    // values
    let mut told: Told = unsafe { std::mem::zeroed() };
    // SAFETY: the call writes one structure of this layout
    let now = unsafe { GetDynamicTimeZoneInformation(&mut told) };
    if now == TIME_ZONE_ID_INVALID {
        return Zone {
            approximate: true,
            ..Zone::utc()
        };
    }
    let length = told.key.iter().position(|unit| *unit == 0);
    let key = String::from_utf16_lossy(&told.key[..length.unwrap_or(told.key.len())]);
    set_to(&key, told.east(now), told.fixed != 0, places)
}

/// Whether `file` is a file of a disk: no pipe, whose reader waits for
/// its writer, and no console or other device.
pub(super) fn on_disk(file: &std::fs::File) -> bool {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: the handle is open for the duration of the borrow
    unsafe { crate::win::GetFileType(file.as_raw_handle()) == crate::win::FILE_TYPE_DISK }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::{DAY, days_from_civil};
    use std::mem::offset_of;
    use std::path::Path;

    const NOWHERE: Places = Places {
        given: None,
        kept: None,
        system: None,
    };

    #[test]
    fn what_the_system_tells_of_its_zone_is_laid_out_as_the_header_lays_it_out() {
        assert_eq!(size_of::<Date>(), 16);
        assert_eq!(size_of::<Told>(), 432);
        assert_eq!(offset_of!(Told, standard_date), 68);
        assert_eq!(offset_of!(Told, standard_bias), 84);
        assert_eq!(offset_of!(Told, daylight_date), 152);
        assert_eq!(offset_of!(Told, daylight_bias), 168);
        assert_eq!(offset_of!(Told, key), 172);
        assert_eq!(offset_of!(Told, fixed), 428);
    }

    #[test]
    fn a_time_zone_of_windows_is_the_zone_that_stands_for_it() {
        let july = days_from_civil(2020, 7, 15) * DAY;
        let january = days_from_civil(2020, 1, 15) * DAY;
        let tokyo = set_to("Tokyo Standard Time", 9 * 3600, false, &NOWHERE);
        assert_eq!(tokyo, Zone::within(Some("Asia/Tokyo"), None));
        assert!(!tokyo.approximate());
        let pacific = set_to("Pacific Standard Time", -8 * 3600, false, &NOWHERE);
        assert_eq!(pacific.offset_at(july), -7 * 3600);
        assert_eq!(pacific.offset_at(january), -8 * 3600);
        // in a year Windows keeps no rule of: war time the year round
        let eastern = set_to("Eastern Standard Time", -5 * 3600, false, &NOWHERE);
        let then = days_from_civil(1943, 1, 15) * DAY;
        assert_eq!(eastern.offset_at(then), -4 * 3600);
    }

    #[test]
    fn a_time_zone_cldr_does_not_know_is_the_offset_the_system_has_now() {
        let july = days_from_civil(2020, 7, 15) * DAY;
        for unknown in ["", "Nowhere Standard Time", "tokyo standard time"] {
            let zone = set_to(unknown, 12_600, false, &NOWHERE);
            assert!(zone.approximate(), "{unknown}");
            assert_eq!(zone.offset_at(july), 12_600);
            assert_eq!(zone.offset_at(-july), 12_600);
            assert_ne!(zone, Zone::utc());
        }
    }

    #[test]
    fn a_system_set_not_to_keep_summer_time_has_one_offset() {
        let july = days_from_civil(2020, 7, 15) * DAY;
        let pacific = set_to("Pacific Standard Time", -8 * 3600, true, &NOWHERE);
        assert!(pacific.approximate());
        assert_eq!(pacific.offset_at(july), -8 * 3600);
    }

    #[test]
    fn the_offset_the_system_has_now_is_that_of_the_time_that_holds() {
        // SAFETY: the structure is one of numbers
        let mut pacific: Told = unsafe { std::mem::zeroed() };
        (pacific.bias, pacific.daylight_bias) = (480, -60);
        assert_eq!(pacific.east(1), -8 * 3600);
        assert_eq!(pacific.east(TIME_ZONE_ID_DAYLIGHT), -7 * 3600);
        assert_eq!(pacific.east(0), -8 * 3600);
        pacific.fixed = 1;
        assert_eq!(pacific.east(TIME_ZONE_ID_DAYLIGHT), -8 * 3600);
        // SAFETY: as above
        let mut kathmandu: Told = unsafe { std::mem::zeroed() };
        kathmandu.bias = -345;
        assert_eq!(kathmandu.east(1), 20_700);
    }

    /// `TIME_ZONE_INFORMATION`, of which the three numbers are read.
    #[repr(C)]
    struct Plain {
        bias: i32,
        standard: [u8; 80],
        standard_bias: i32,
        daylight: [u8; 80],
        daylight_bias: i32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTimeZoneInformation(told: *mut Plain) -> u32;
    }

    #[test]
    fn the_zone_of_the_system_has_the_offset_windows_has_now() {
        assert_eq!(size_of::<Plain>(), 172);
        // SAFETY: the structure is one of numbers
        let mut told: Plain = unsafe { std::mem::zeroed() };
        // SAFETY: the call writes one structure of this size
        let now = unsafe { GetTimeZoneInformation(&mut told) };
        let behind = told.bias
            + match now {
                TIME_ZONE_ID_DAYLIGHT => told.daylight_bias,
                _ => told.standard_bias,
            };
        let zone = Zone::of(None);
        let instant = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        assert_eq!(zone.offset_at(instant.as_secs() as i64), -behind * 60);
    }

    /// What `TZ` names is opened and read; a pipe with nobody writing
    /// to it, and a console, would be read without end.
    #[test]
    fn what_is_no_file_of_a_disk_is_not_read_and_not_waited_on() {
        use core::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateNamedPipeW(
                name: *const u16,
                open_mode: u32,
                pipe_mode: u32,
                instances: u32,
                out_size: u32,
                in_size: u32,
                timeout: u32,
                security: *const c_void,
            ) -> *mut c_void;
        }
        const PIPE_ACCESS_DUPLEX: u32 = 3;
        let pipe = format!(r"\\.\pipe\alt-os-zone-{}", std::process::id());
        let name: Vec<u16> = pipe.encode_utf16().chain([0]).collect();
        // ends enough for every opening the reading may make
        let ends: Vec<_> = (0..4)
            .map(|_| {
                // SAFETY: the name ends in NUL and no security is given
                let end = unsafe {
                    let none = std::ptr::null();
                    CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_DUPLEX, 0, 8, 4096, 4096, 0, none)
                };
                crate::win::owned(end).unwrap()
            })
            .collect();
        // the pipe can be opened, and a reader of it would wait
        let opened = std::fs::File::open(&pipe).unwrap();
        assert!(!on_disk(&opened));
        drop(opened);
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let named = [pipe.as_str(), r"\\.\CONIN$", r"\\.\NUL", r"\\.\CON"];
            for name in named {
                assert!(Zone::read(Path::new(name)).is_none(), "{name}");
                assert_eq!(Zone::within(Some(name), None), Zone::utc(), "{name}");
            }
            tell.send(()).unwrap();
        });
        let waited = std::time::Duration::from_secs(20);
        assert_eq!(told.recv_timeout(waited), Ok(()), "a reading still waits");
        drop(ends);
        let file = crate::temp::NamedTempFile::new().unwrap();
        assert!(on_disk(file.as_file()));
    }
}
