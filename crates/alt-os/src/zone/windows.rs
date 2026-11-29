//! The zones of Windows, asked of the ICU library the system comes with
//! since Windows 10 1903: it holds the zone database and knows which of
//! its zones the system is set to.
//!
//! The library is loaded when a zone is first asked for and not with the
//! program, which most of the time asks for none.

use super::Zone;
use crate::win;
use core::ffi::{c_char, c_void};
use std::mem::transmute;
use std::path::Path;
use std::sync::OnceLock;

const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
/// `UCAL_GREGORIAN`
const GREGORIAN: i32 = 1;
/// `UCAL_ZONE_OFFSET` and `UCAL_DST_OFFSET`
const ZONE_OFFSET: i32 = 15;
const DST_OFFSET: i32 = 16;
/// `UCAL_TZ_TRANSITION_NEXT`
const NEXT: i32 = 0;

/// The changes of a zone are listed from the first instant of 1800 to
/// the first of 2200, in milliseconds since the epoch.
const FROM: f64 = -5_364_662_400_000.0;
const TO: f64 = 7_258_118_400_000.0;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: win::HANDLE, flags: u32) -> *mut c_void;
    fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *const c_void;
}

/// A calendar of the library; an error is a status above zero.
type Calendar = *mut c_void;

type OpenFn = unsafe extern "C" fn(*const u16, i32, *const c_char, i32, *mut i32) -> Calendar;
type CloseFn = unsafe extern "C" fn(Calendar);
type SetMillisFn = unsafe extern "C" fn(Calendar, f64, *mut i32);
type GetFn = unsafe extern "C" fn(Calendar, i32, *mut i32) -> i32;
type NextChangeFn = unsafe extern "C" fn(Calendar, i32, *mut f64, *mut i32) -> i8;
type CanonicalFn = unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i8, *mut i32) -> i32;

struct Icu {
    open: OpenFn,
    close: CloseFn,
    set_millis: SetMillisFn,
    get: GetFn,
    next_change: NextChangeFn,
    canonical: CanonicalFn,
}

fn icu() -> Option<&'static Icu> {
    static ICU: OnceLock<Option<Icu>> = OnceLock::new();
    ICU.get_or_init(|| {
        let name: Vec<u16> = "icu.dll".encode_utf16().chain([0]).collect();
        // SAFETY: the name ends in NUL, and the library is looked for in
        // the directory of the system alone
        let library = unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if library.is_null() {
            return None;
        }
        let function = |name: &core::ffi::CStr| {
            // SAFETY: the library is loaded and stays so, and the name
            // ends in NUL
            let address = unsafe { GetProcAddress(library, name.as_ptr()) };
            (!address.is_null()).then_some(address)
        };
        let next_change = function(c"ucal_getTimeZoneTransitionDate")?;
        let canonical = function(c"ucal_getCanonicalTimeZoneID")?;
        // SAFETY: each address is that of the function of the name, whose
        // signature the headers of the library give as its type here
        // spells it
        unsafe {
            Some(Icu {
                open: transmute::<*const c_void, OpenFn>(function(c"ucal_open")?),
                close: transmute::<*const c_void, CloseFn>(function(c"ucal_close")?),
                set_millis: transmute::<*const c_void, SetMillisFn>(function(c"ucal_setMillis")?),
                get: transmute::<*const c_void, GetFn>(function(c"ucal_get")?),
                next_change: transmute::<*const c_void, NextChangeFn>(next_change),
                canonical: transmute::<*const c_void, CanonicalFn>(canonical),
            })
        }
    })
    .as_ref()
}

/// An open calendar, closed when dropped.
struct Open(&'static Icu, Calendar);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the calendar was opened by this library and is closed once
        unsafe { (self.0.close)(self.1) };
    }
}

impl Open {
    /// The seconds the zone is east of UTC at `instant`, in milliseconds
    /// since the epoch.
    fn offset_at(&self, instant: f64) -> Option<i32> {
        let mut status = 0;
        // SAFETY: the calendar is open, and each call writes its status
        // where it is pointed to
        let milliseconds = unsafe {
            (self.0.set_millis)(self.1, instant, &mut status);
            (self.0.get)(self.1, ZONE_OFFSET, &mut status)
                + (self.0.get)(self.1, DST_OFFSET, &mut status)
        };
        (status <= 0).then_some(milliseconds / 1000)
    }

    /// The first change of the zone after `instant`.
    fn change_after(&self, instant: f64) -> Option<f64> {
        let (mut status, mut change) = (0, 0.0);
        // SAFETY: as above, and the instant of the change is written
        // where it is pointed to
        let found = unsafe {
            (self.0.set_millis)(self.1, instant, &mut status);
            (self.0.next_change)(self.1, NEXT, &mut change, &mut status)
        };
        (found != 0 && status <= 0).then_some(change)
    }
}

/// The zone the calendar opened for `name` is in; the zone of the system
/// for no name.
fn listed(name: Option<&[u16]>) -> Option<Zone> {
    let icu = icu()?;
    let (id, length) = name.map_or((std::ptr::null(), 0), |name| (name.as_ptr(), name.len()));
    let mut status = 0;
    // SAFETY: the name is that many units long, the locale ends in NUL
    // and the status is written where it is pointed to
    let calendar = unsafe { (icu.open)(id, length as i32, c"".as_ptr(), GREGORIAN, &mut status) };
    if calendar.is_null() || status > 0 {
        return None;
    }
    let calendar = Open(icu, calendar);
    let first = calendar.offset_at(FROM)?;
    let mut changes = Vec::new();
    let (mut at, mut offset) = (FROM, first);
    while let Some(change) = calendar.change_after(at).filter(|change| *change < TO) {
        let after = calendar.offset_at(change)?;
        // a change of the name of the time alone moves no clock
        if after != offset {
            changes.push(((change / 1000.0) as i64, after));
            offset = after;
        }
        at = change;
    }
    Some(Zone {
        changes,
        first,
        rule: None,
    })
}

/// [`Zone::of`] on Windows.
pub fn of(tz: Option<&str>) -> Zone {
    let Some(tz) = tz else {
        return listed(None).unwrap_or_else(Zone::utc);
    };
    let name = tz.strip_prefix(':').unwrap_or(tz);
    if name.is_empty() {
        return Zone::utc();
    }
    let file = Path::new(name)
        .is_absolute()
        .then(|| Zone::read(Path::new(name)));
    let named = file.flatten().or_else(|| named(name));
    let spelled = || Some(Zone::ruled(super::rule::parse(name)?));
    named.or_else(spelled).unwrap_or_else(Zone::utc)
}

/// Names the library has of its own making, kept from an old list of
/// Java: the zone database never had them, and to the other systems they
/// name nothing.
const ITS_OWN: [&str; 25] = [
    "ACT", "AET", "AGT", "ART", "AST", "BET", "BST", "CAT", "CNT", "CST", "CTT", "EAT", "ECT",
    "IET", "IST", "JST", "MIT", "NET", "NST", "PLT", "PNT", "PRT", "PST", "SST", "VST",
];

/// The zone the zone database has under `name`.
fn named(name: &str) -> Option<Zone> {
    if ITS_OWN.contains(&name) {
        return None;
    }
    let icu = icu()?;
    let name: Vec<u16> = name.encode_utf16().collect();
    let mut canonical = [0u16; 128];
    let (mut known, mut status) = (0, 0);
    // SAFETY: the name is that many units long, the canonical name is
    // written to at most the room given, and the two answers where they
    // are pointed to
    unsafe {
        (icu.canonical)(
            name.as_ptr(),
            name.len() as i32,
            canonical.as_mut_ptr(),
            canonical.len() as i32,
            &mut known,
            &mut status,
        )
    };
    // a name the database does not have is no error to a calendar, which
    // takes it for UTC
    (status <= 0 && known != 0).then(|| listed(Some(&name)))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::{DAY, days_from_civil};

    /// The same dates as the files of the zone database are asked for.
    #[test]
    fn the_zones_of_the_database_are_told_by_the_system() {
        let april = days_from_civil(2005, 4, 7) * DAY + 22 * 3600;
        let january = days_from_civil(2005, 1, 7) * DAY + 22 * 3600;
        for (name, in_april, in_january) in [
            ("Asia/Tokyo", 9 * 3600, 9 * 3600),
            ("America/New_York", -4 * 3600, -5 * 3600),
            ("America/Sao_Paulo", -3 * 3600, -2 * 3600),
            ("Europe/Dublin", 3600, 0),
            ("Asia/Kathmandu", 20_700, 20_700),
            ("Australia/Lord_Howe", 37_800, 39_600),
        ] {
            let zone = Zone::of(Some(name));
            assert_eq!(zone.offset_of_local(april), in_april, "{name}");
            assert_eq!(zone.offset_of_local(january), in_january, "{name}");
            assert_eq!(Zone::of(Some(&format!(":{name}"))), zone, "{name}");
        }
        let new_york = Zone::of(Some("America/New_York"));
        let summer = days_from_civil(2090, 7, 1) * DAY + 12 * 3600;
        let winter = days_from_civil(2090, 1, 1) * DAY + 12 * 3600;
        assert_eq!(new_york.offset_of_local(summer), -4 * 3600);
        assert_eq!(new_york.offset_of_local(winter), -5 * 3600);
        let monrovia = Zone::of(Some("Africa/Monrovia"));
        let noon = days_from_civil(1971, 6, 1) * DAY + 12 * 3600;
        assert_eq!(monrovia.offset_of_local(noon), -2670);
    }

    #[test]
    fn what_is_no_zone_of_the_database_spells_a_rule_or_is_utc() {
        for nothing in ["", ":", "Nowhere/Zone", ":Nowhere/Zone", "Asia/"] {
            assert_eq!(Zone::of(Some(nothing)), Zone::utc(), "{nothing}");
        }
        assert_eq!(Zone::of(Some("JST-9")).offset_at(0), 9 * 3600);
        assert_eq!(Zone::of(Some(":<+0330>-3:30")).offset_at(0), 12_600);
        // a name the library would make a zone of that the database does
        // not have is the rule it spells, by which what follows the name
        // is how far west the zone is
        assert_eq!(Zone::of(Some("GMT+3")).offset_at(0), -3 * 3600);
        assert_eq!(Zone::of(Some("GMT-5:30")).offset_at(0), 19_800);
    }

    #[test]
    fn a_short_name_is_a_zone_only_where_the_database_has_it() {
        // the library alone takes these for Los Angeles, Tokyo, Calcutta
        for its_own in ITS_OWN {
            assert_eq!(Zone::of(Some(its_own)), Zone::utc(), "{its_own}");
            assert_eq!(Zone::of(Some(&format!(":{its_own}"))), Zone::utc());
        }
        let july = days_from_civil(2026, 7, 15) * DAY;
        let january = days_from_civil(2026, 1, 15) * DAY;
        // files of the database, of one offset the year round
        for (name, offset) in [("EST", -5), ("MST", -7), ("HST", -10), ("UTC", 0)] {
            let zone = Zone::of(Some(name));
            assert_eq!(zone.offset_at(january), offset * 3600, "{name}");
            assert_eq!(zone.offset_at(july), offset * 3600, "{name}");
        }
        let eastern = Zone::of(Some("EST5EDT"));
        assert_eq!(eastern.offset_at(january), -5 * 3600);
        assert_eq!(eastern.offset_at(july), -4 * 3600);
        // and with what a rule needs after it, a short name spells one
        assert_eq!(Zone::of(Some("PST8")).offset_at(july), -8 * 3600);
    }

    /// `TIME_ZONE_INFORMATION`, of which the first number is read: the
    /// minutes the time of the zone is behind UTC without daylight saving.
    #[repr(C)]
    struct Told {
        bias: i32,
        rest: [u8; 168],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTimeZoneInformation(told: *mut Told) -> u32;
    }

    #[test]
    fn the_zone_of_the_system_is_the_one_windows_is_set_to() {
        assert_eq!(size_of::<Told>(), 172);
        let mut told = Told {
            bias: 0,
            rest: [0; 168],
        };
        // SAFETY: the call writes one structure of this size
        unsafe { GetTimeZoneInformation(&mut told) };
        let zone = Zone::of(None);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let now = now.as_secs() as i64;
        // the two offsets a year has, of which the standard one is the
        // lesser north of the equator and the greater south of it
        let year: Vec<i32> = (0..12)
            .map(|month| zone.offset_at(now + month * 30 * DAY))
            .collect();
        assert!(year.contains(&(-told.bias * 60)), "{year:?} {}", told.bias);
    }
}
