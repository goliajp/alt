//! The zone database this crate carries: every zone of a release of the
//! IANA time zone database, compiled by the `zic` of that release into the
//! file a system keeps of it, and the table of CLDR that tells which of
//! them a time zone of Windows is. `scripts/zone-database.py` writes the
//! file from the published sources and spells its layout.
//!
//! The zone database is in the public domain. The table of CLDR is data
//! of Unicode, under the licence in `LICENSE-UNICODE.md` at the root of
//! the crate.

/// The release of the zone database carried.
pub(super) const RELEASE: &str = "2026f";
/// The release of CLDR the table of the time zones of Windows is of.
pub(super) const CLDR: &str = "49";

static CARRIED: &[u8] = include_bytes!("database.bin");

const HEAD: usize = 56;
/// What a record of a zone and one of a time zone of Windows take.
const ZONE: usize = 12;
const WINDOWS: usize = 8;

fn number(bytes: &[u8], at: usize) -> Option<usize> {
    let four = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(four.try_into().ok()?) as usize)
}

/// The four parts that follow the head of a database.
struct Parts<'a> {
    zones: &'a [u8],
    windows: &'a [u8],
    names: &'a [u8],
    files: &'a [u8],
}

fn parts(database: &[u8]) -> Option<Parts<'_>> {
    let [zones, windows, names, files] = [40, 44, 48, 52].map(|at| number(database, at));
    let rest = database.get(HEAD..)?;
    let (zones, rest) = rest.split_at_checked(zones?.checked_mul(ZONE)?)?;
    let (windows, rest) = rest.split_at_checked(windows?.checked_mul(WINDOWS)?)?;
    let (names, rest) = rest.split_at_checked(names?)?;
    let files = rest.get(..files?)?;
    Some(Parts {
        zones,
        windows,
        names,
        files,
    })
}

impl<'a> Parts<'a> {
    /// The name that begins at `at` of the names.
    fn name(&self, at: usize) -> Option<&'a [u8]> {
        self.names.get(at..)?.split(|byte| *byte == 0).next()
    }

    /// The record among `records`, each `width` bytes and in the order
    /// of the names they begin with, whose name is `wanted`.
    fn record(&self, records: &'a [u8], width: usize, wanted: &[u8]) -> Option<&'a [u8]> {
        let (mut from, mut to) = (0, records.len() / width);
        while from < to {
            let middle = from + (to - from) / 2;
            let record = records.get(middle * width..(middle + 1) * width)?;
            match self.name(number(record, 0)?)?.cmp(wanted) {
                std::cmp::Ordering::Less => from = middle + 1,
                std::cmp::Ordering::Greater => to = middle,
                std::cmp::Ordering::Equal => return Some(record),
            }
        }
        None
    }

    fn file(&self, zone: &[u8]) -> Option<&'a [u8]> {
        let (begins, length) = (number(zone, 4)?, number(zone, 8)?);
        self.files.get(begins..begins.checked_add(length)?)
    }
}

/// The compiled file of the zone the database has under `name`.
pub(super) fn zone(name: &str) -> Option<&'static [u8]> {
    let parts = parts(CARRIED)?;
    parts.file(parts.record(parts.zones, ZONE, name.as_bytes())?)
}

/// The name of the zone that stands for the time zone Windows keeps
/// under the key `name`, wherever in the world the machine is.
pub(super) fn of_windows(name: &str) -> Option<&'static str> {
    let parts = parts(CARRIED)?;
    let record = parts.record(parts.windows, WINDOWS, name.as_bytes())?;
    let zone = number(record, 4)?.checked_mul(ZONE)?;
    let zone = parts.zones.get(zone..zone.checked_add(ZONE)?)?;
    std::str::from_utf8(parts.name(number(zone, 0)?)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::{DAY, days_from_civil, tzif};

    /// A field of the head, without the NULs that fill it.
    fn field(at: usize) -> &'static str {
        let field = &CARRIED[at..at + 16];
        let length = field.iter().position(|byte| *byte == 0).unwrap();
        std::str::from_utf8(&field[..length]).unwrap()
    }

    fn names(records: &[u8], width: usize) -> Vec<&'static str> {
        let parts = parts(CARRIED).unwrap();
        let name = |record: &[u8]| parts.name(number(record, 0).unwrap()).unwrap();
        let names = records.chunks_exact(width).map(name);
        names
            .map(|name| std::str::from_utf8(name).unwrap())
            .collect()
    }

    #[test]
    fn the_file_is_whole_and_of_the_releases_this_says_it_carries() {
        assert_eq!(&CARRIED[..8], b"altzone1");
        assert_eq!(field(8), RELEASE);
        assert_eq!(field(24), CLDR);
        let (whole, sum) = CARRIED.split_at(CARRIED.len() - 8);
        let fnv = whole.iter().fold(0xCBF2_9CE4_8422_2325u64, |state, byte| {
            (state ^ u64::from(*byte)).wrapping_mul(0x100_0000_01B3)
        });
        assert_eq!(sum, fnv.to_be_bytes());
        let parts = parts(CARRIED).unwrap();
        let length = HEAD + parts.zones.len() + parts.windows.len() + parts.names.len();
        assert_eq!(length + parts.files.len() + 8, CARRIED.len());
        // what release 2026f and CLDR 49 come to
        assert_eq!(parts.zones.len() / ZONE, 598);
        assert_eq!(parts.windows.len() / WINDOWS, 142);
        assert_eq!(CARRIED.len(), 227_838);
    }

    #[test]
    fn every_name_is_found_and_names_a_zone_that_is_read() {
        let parts = parts(CARRIED).unwrap();
        let zones = names(parts.zones, ZONE);
        assert!(zones.is_sorted_by(|a, b| a.as_bytes() < b.as_bytes()));
        for name in &zones {
            let file = zone(name).unwrap_or_else(|| panic!("{name}"));
            assert!(tzif::parse(file).is_some(), "{name}");
        }
        let windows = names(parts.windows, WINDOWS);
        assert!(windows.is_sorted_by(|a, b| a.as_bytes() < b.as_bytes()));
        for name in &windows {
            let stands = of_windows(name).unwrap_or_else(|| panic!("{name}"));
            assert!(zones.contains(&stands), "{name} {stands}");
        }
        for nothing in [
            "",
            "Asia",
            "Asia/",
            "Asia/Tokyo ",
            "asia/tokyo",
            "Zulu0",
            "\0",
        ] {
            assert!(zone(nothing).is_none(), "{nothing:?}");
            assert!(of_windows(nothing).is_none(), "{nothing:?}");
        }
        assert_eq!(of_windows("Tokyo Standard Time"), Some("Asia/Tokyo"));
        assert_eq!(of_windows("UTC"), Some("Etc/UTC"));
        assert_eq!(
            of_windows("Pacific Standard Time"),
            Some("America/Los_Angeles")
        );
        // a link and what it is a link to are one file
        assert_eq!(zone("Japan"), zone("Asia/Tokyo"));
        assert_eq!(
            zone("Japan").unwrap().as_ptr(),
            zone("Asia/Tokyo").unwrap().as_ptr()
        );
    }

    /// What the releases of 2026 changed, each as the last of them has it.
    #[test]
    fn the_zones_are_those_of_the_release() {
        let at = |name: &str, year, month, day| {
            let zone = tzif::parse(zone(name).unwrap()).unwrap();
            zone.offset_at(days_from_civil(year, month, day) * DAY + 12 * 3600)
        };
        // 2026f: Cuba does not fall back in November 2026
        assert_eq!(at("America/Havana", 2026, 11, 15), -4 * 3600);
        assert_eq!(at("America/Havana", 2025, 11, 15), -5 * 3600);
        // 2026e: Manitoba stays five hours west from October 2026 on
        assert_eq!(at("America/Winnipeg", 2027, 1, 15), -5 * 3600);
        assert_eq!(at("America/Winnipeg", 2026, 1, 15), -6 * 3600);
        // 2026c: Morocco keeps UTC from September 2026 on
        assert_eq!(at("Africa/Casablanca", 2027, 7, 1), 0);
        assert_eq!(at("Africa/Casablanca", 2025, 7, 1), 3600);
    }

    #[test]
    fn a_database_cut_short_is_one_with_nothing_in_it() {
        for length in 0..HEAD + 64 {
            let cut = &CARRIED[..length];
            let found = parts(cut).and_then(|parts| {
                let record = parts.record(parts.zones, ZONE, b"Asia/Tokyo")?;
                parts.file(record)
            });
            assert!(found.is_none(), "{length}");
        }
    }
}
