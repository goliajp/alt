//! The time zone a caller is in: how far east of UTC its local time is at
//! each instant. It is read from what the caller's `TZ` names, or from the
//! system's `/etc/localtime`, without the C library, whose zone is one for
//! the whole process and cannot be a caller's while another thread asks
//! for another's.

use std::io::Read;
use std::path::Path;

mod rule;
mod tzif;
#[cfg(windows)]
mod windows;

use rule::Rule;

#[cfg(unix)]
const ZONES: &str = "/usr/share/zoneinfo";
#[cfg(unix)]
const SYSTEM: &str = "/etc/localtime";
const DAY: i64 = 86_400;

/// No file of the zone database is longer than this. The code the
/// database comes with takes at most 2000 changes, 256 kinds of local
/// time, 50 letters and 50 leap seconds from a table, which with both
/// tables of a file and its last line comes to less than 34 KiB.
const LONGEST: u64 = 64 << 10;

/// The days from the epoch to a day of the Gregorian calendar; `month`
/// is 1 to 12.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    // the year begins in March, so that the leap day ends it
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, the month and the day of the month that lie `days` from the
/// epoch.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

pub fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// How far east of UTC local time is, in seconds, at every instant.
#[derive(Debug, PartialEq, Eq)]
pub struct Zone {
    /// the instants local time changes at, ascending, each with the
    /// offset from it on
    changes: Vec<(i64, i32)>,
    /// the offset before the first of them
    first: i32,
    /// what holds from the last of them on, where the zone says
    rule: Option<Rule>,
}

impl Zone {
    pub fn utc() -> Self {
        Zone {
            changes: Vec::new(),
            first: 0,
            rule: None,
        }
    }

    /// The zone a process with `tz` for its `TZ` is in, as the C library
    /// reads it: the system's zone where it is not set, UTC where it is
    /// empty, else the file of the zone database it names, with or
    /// without a colon before the name, else the POSIX rule it spells.
    /// What names neither is UTC, as it is to the C library.
    ///
    /// Windows has no files of the zone database. The zone of the system
    /// and a zone `tz` names are asked of the ICU library of the system,
    /// which lists the changes of a zone from 1800 to 2200; a file is
    /// read where `tz` is the whole path of one. The short names that
    /// library has of its own and the zone database has not (`PST`,
    /// `JST`, `IST` and 22 more) name no zone, as on the other systems.
    /// Before Windows 10 1903 there is no such library, and both are
    /// UTC.
    #[cfg(unix)]
    pub fn of(tz: Option<&str>) -> Self {
        Self::found(tz, Path::new(SYSTEM), Path::new(ZONES))
    }

    /// As on the other systems; see there.
    #[cfg(windows)]
    pub fn of(tz: Option<&str>) -> Self {
        windows::of(tz)
    }

    /// [`Self::of`], with the file of the system's zone at `system` and
    /// the files of the zone database under `zones`.
    #[cfg(any(unix, test))]
    fn found(tz: Option<&str>, system: &Path, zones: &Path) -> Self {
        let Some(tz) = tz else {
            return Self::read(system).unwrap_or_else(Self::utc);
        };
        let name = tz.strip_prefix(':').unwrap_or(tz);
        if name.is_empty() {
            return Self::utc();
        }
        let named = Self::read(&zones.join(name));
        let spelled = || Some(Self::ruled(rule::parse(name)?));
        named.or_else(spelled).unwrap_or_else(Self::utc)
    }

    /// The zone the file at `path` is of. What `TZ` names may be a pipe,
    /// a device or a file without end: only a plain file no longer than
    /// [`LONGEST`] is read, and nothing else is waited on.
    fn read(path: &Path) -> Option<Self> {
        let plain = |file: &std::fs::Metadata| file.is_file() && file.len() <= LONGEST;
        std::fs::metadata(path).ok().filter(plain)?;
        // a pipe put there since is not waited on for its writer
        let mut open = std::fs::File::options();
        open.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut open, crate::sys::O_NONBLOCK);
        let file = open.open(path).ok()?;
        file.metadata().ok().filter(plain)?;
        let mut bytes = Vec::new();
        file.take(LONGEST + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= LONGEST).then(|| tzif::parse(&bytes))?
    }

    fn ruled(rule: Rule) -> Self {
        Zone {
            first: rule.standard(),
            changes: Vec::new(),
            rule: Some(rule),
        }
    }

    /// The seconds local time is east of UTC by at `instant`, which is
    /// in seconds since the epoch.
    pub fn offset_at(&self, instant: i64) -> i32 {
        let later = self.changes.partition_point(|(at, _)| *at <= instant);
        match (&self.rule, later.checked_sub(1)) {
            (Some(rule), _) if later == self.changes.len() => rule.offset_at(instant),
            (_, Some(last)) => self.changes[last].1,
            (_, None) => self.first,
        }
    }

    /// The offset of the local time that reads `wall`, the seconds its
    /// date and time of day would be from the epoch in UTC. A time the
    /// zone has twice is the earlier of the two, and one it skips is read
    /// by the offset before the skip.
    pub fn offset_of_local(&self, wall: i64) -> i32 {
        let before = self.offset_at(wall.saturating_sub(DAY));
        let after = self.offset_at(wall.saturating_add(DAY));
        let holds = |offset: i32| self.offset_at(wall.saturating_sub(offset.into())) == offset;
        if !holds(before) && holds(after) {
            return after;
        }
        before
    }
}

#[cfg(test)]
mod tests;
