//! The time zone a caller is in: how far east of UTC its local time is at
//! each instant. It is read from what the caller's `TZ` names, or from what
//! the system is set to, without the C library, whose zone is one for the
//! whole process and cannot be a caller's while another thread asks for
//! another's.
//!
//! A zone `TZ` names is a compiled file of the IANA time zone database.
//! It is looked for in the directory `TZDIR` names, then in the directory
//! the system keeps the database in (`/usr/share/zoneinfo`; Windows has
//! none), then in the database this crate carries, which is release
//! [`CARRIED`] and has every name of it. So a system without the files,
//! as Windows and many containers are, knows the same zones as one with
//! them, and a newer release is put before the one carried by naming a
//! directory of its compiled files in `TZDIR`.

use std::io::Read;
use std::path::Path;

mod database;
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

/// The release of the IANA time zone database this crate carries.
pub const CARRIED: &str = database::RELEASE;
/// The release of CLDR whose table [`of_windows`] reads.
pub const CLDR: &str = database::CLDR;

/// The name of the zone of the zone database that stands for the time
/// zone Windows keeps under the key `name` (`Tokyo Standard Time`),
/// wherever in the world the machine is; none for a key CLDR does not
/// list.
pub fn of_windows(name: &str) -> Option<&'static str> {
    database::of_windows(name)
}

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
    /// whether this is the one offset the system told of the present,
    /// held for every instant
    approximate: bool,
}

/// Where zones are looked for.
struct Places<'a> {
    /// the directory `TZDIR` names
    given: Option<&'a Path>,
    /// the directory the system keeps the zone database in
    kept: Option<&'a Path>,
    /// the file of the zone the system is set to
    system: Option<&'a Path>,
}

impl Places<'_> {
    /// The zone of the zone database under `name`.
    fn named(&self, name: &str) -> Option<Zone> {
        let directories = [self.given, self.kept].into_iter().flatten();
        let mut files = directories.filter_map(|directory| Zone::read(&directory.join(name)));
        files.next().or_else(|| Zone::carried(name))
    }

    /// The zone the system is set to.
    fn local(&self) -> Zone {
        #[cfg(windows)]
        if self.system.is_none() {
            return windows::system(self);
        }
        let read = self.system.and_then(Zone::read);
        read.unwrap_or_else(Zone::utc)
    }
}

impl Zone {
    pub fn utc() -> Self {
        Self::fixed(0)
    }

    /// The zone that is `offset` seconds east of UTC at every instant.
    fn fixed(offset: i32) -> Self {
        Zone {
            changes: Vec::new(),
            first: offset,
            rule: None,
            approximate: false,
        }
    }

    /// The zone a process with `tz` for its `TZ` is in, as the C library
    /// reads it: the system's zone where it is not set, UTC where it is
    /// empty, else the zone of the zone database it names, with or
    /// without a colon before the name, else the POSIX rule it spells.
    /// What names neither is UTC, as it is to the C library.
    ///
    /// A name is looked for as the module says, with the `TZDIR` of this
    /// process; [`Self::within`] takes another's. A whole path names the
    /// file at it.
    ///
    /// The zone of the system is the file `/etc/localtime` on Linux and
    /// macOS, and UTC where there is none. On Windows it is the zone of
    /// the database that CLDR has stand for the time zone the system is
    /// set to. Where CLDR knows no such time zone, or the system is set
    /// not to keep summer time, the zone is the one offset the system
    /// has now, at every instant, and [`Self::approximate`] says so.
    pub fn of(tz: Option<&str>) -> Self {
        let given = std::env::var_os("TZDIR").filter(|given| !given.is_empty());
        Self::within(tz, given.as_deref().map(Path::new))
    }

    /// [`Self::of`] for a caller whose `TZDIR` names `directory`, or is
    /// not set.
    pub fn within(tz: Option<&str>, directory: Option<&Path>) -> Self {
        let places = Places {
            given: directory,
            #[cfg(unix)]
            kept: Some(Path::new(ZONES)),
            #[cfg(unix)]
            system: Some(Path::new(SYSTEM)),
            #[cfg(windows)]
            kept: None,
            #[cfg(windows)]
            system: None,
        };
        Self::found(tz, &places)
    }

    fn found(tz: Option<&str>, places: &Places) -> Self {
        let Some(tz) = tz else {
            return places.local();
        };
        let name = tz.strip_prefix(':').unwrap_or(tz);
        if name.is_empty() {
            return Self::utc();
        }
        let whole = Path::new(name).is_absolute();
        let named = match whole {
            true => Self::read(Path::new(name)),
            false => places.named(name),
        };
        let spelled = || Some(Self::ruled(rule::parse(name)?));
        named.or_else(spelled).unwrap_or_else(Self::utc)
    }

    /// The zone this crate carries under `name`, whatever the system has
    /// under it.
    pub fn carried(name: &str) -> Option<Self> {
        tzif::parse(database::zone(name)?)
    }

    /// Whether the zone is one offset held for every instant because the
    /// system told no more than the offset it has now: its past and its
    /// summer time are not known.
    pub fn approximate(&self) -> bool {
        self.approximate
    }

    /// The zone the file at `path` is of. What `TZ` names may be a pipe,
    /// a device or a file without end: only a plain file no longer than
    /// [`LONGEST`] is read, and nothing else is waited on.
    fn read(path: &Path) -> Option<Self> {
        let plain = |file: &std::fs::Metadata| file.is_file() && file.len() <= LONGEST;
        // Windows tells a pipe asked about by its name as a plain file,
        // and takes an end of the pipe to ask: there the file is opened
        // once and asked what it is then
        #[cfg(unix)]
        std::fs::metadata(path).ok().filter(plain)?;
        // a pipe put there since is not waited on for its writer
        let mut open = std::fs::File::options();
        open.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut open, crate::sys::O_NONBLOCK);
        let file = open.open(path).ok()?;
        #[cfg(windows)]
        windows::on_disk(&file).then_some(())?;
        file.metadata().ok().filter(plain)?;
        let mut bytes = Vec::new();
        file.take(LONGEST + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= LONGEST).then(|| tzif::parse(&bytes))?
    }

    fn ruled(rule: Rule) -> Self {
        let standard = rule.standard();
        Zone {
            rule: Some(rule),
            ..Self::fixed(standard)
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
