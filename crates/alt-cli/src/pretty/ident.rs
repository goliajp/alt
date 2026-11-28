//! Who a commit names as its author or its committer, and when, as the
//! placeholders of a format print them.

use alt_bytes::ByteSlice;

/// The moment a date is told from, and the zone it is told in.
#[derive(Clone, Copy)]
pub(crate) struct Clock {
    /// seconds since the epoch
    pub(crate) now: i64,
    /// how far east of UTC local time is now, in seconds
    pub(crate) east: i32,
}

/// Who an `author` or `committer` line names, and when.
pub(crate) struct Ident<'a> {
    name: &'a [u8],
    email: &'a [u8],
    seconds: &'a [u8],
    zone: &'a [u8],
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

impl<'a> Ident<'a> {
    pub(crate) fn of(line: &'a [u8]) -> Self {
        let (name, rest) = match line.find(b" <") {
            Some(at) => (&line[..at], &line[at + 2..]),
            None => (&[][..], line),
        };
        let (email, rest) = match rest.find_byte(b'>') {
            Some(at) => (&rest[..at], rest[at + 1..].trim()),
            None => (&[][..], &[][..]),
        };
        let (seconds, zone) = match rest.find_byte(b' ') {
            Some(at) => (&rest[..at], &rest[at + 1..]),
            None => (rest, &[][..]),
        };
        Ident {
            name,
            email,
            seconds,
            zone,
        }
    }

    pub(crate) fn seconds(&self) -> Option<i64> {
        self.seconds.to_str().ok()?.parse().ok()
    }

    /// Adds the part of the ident the letter `what` of a placeholder
    /// names, where it is one told without a clock; `false` where it is
    /// none.
    pub(crate) fn put(&self, out: &mut Vec<u8>, what: u8) -> bool {
        let local = self.email.find_byte(b'@').unwrap_or(self.email.len());
        match what {
            b'n' | b'N' => out.extend_from_slice(self.name),
            b'e' | b'E' => out.extend_from_slice(self.email),
            b'l' | b'L' => out.extend_from_slice(&self.email[..local]),
            b't' => out.extend_from_slice(self.seconds),
            b'd' | b'D' | b'i' | b'I' | b's' => {
                out.extend_from_slice(self.date(what).unwrap_or_default().as_bytes());
            }
            _ => return false,
        }
        true
    }

    /// [`put`](Self::put), and the dates told from `clock`: `r` for how
    /// long ago, `h` for git's `human` date.
    pub(crate) fn write(&self, out: &mut Vec<u8>, what: u8, clock: &Clock) -> bool {
        if self.put(out, what) {
            return true;
        }
        let date = match what {
            b'r' => self.seconds().map(|then| relative(then, clock.now)),
            b'h' => self.human(clock),
            _ => return false,
        };
        out.extend_from_slice(date.unwrap_or_default().as_bytes());
        true
    }

    /// The zone the ident carries: as it is written, as the number git
    /// reads it for, and in minutes east of UTC.
    fn east(&self) -> Option<(&'a str, i64, i64)> {
        let zone = self.zone.to_str().ok()?;
        let (sign, digits) = match zone.split_at_checked(1)? {
            ("-", digits) => (-1, digits),
            ("+", digits) => (1, digits),
            _ => return None,
        };
        let digits: i64 = digits.parse().ok()?;
        Some((
            zone,
            sign * digits,
            sign * (digits / 100 * 60 + digits % 100),
        ))
    }

    /// The date as git's `human` format has it: the less of it the
    /// nearer it is to now, and a date of today as how long ago it was.
    fn human(&self, clock: &Clock) -> Option<String> {
        let seconds = self.seconds()?;
        let (_, zone, east) = self.east()?;
        let day_of = |local: i64| alt_os::zone::civil_from_days(local.div_euclid(86_400));
        let local = seconds + east * 60;
        let (year, month, day) = day_of(local);
        let now_east = i64::from(clock.east) / 60;
        let (this_year, this_month, today) = day_of(clock.now + now_east * 60);
        let now_zone = now_east / 60 * 100 + now_east % 60;
        let same_month = year == this_year && month == this_month;
        if same_month && day == today {
            return Some(relative(seconds, clock.now));
        }
        let hide_date = same_month && day < today && day + 5 > today;
        let hide_zone = zone == now_zone || !hide_date;
        let of_day = local.rem_euclid(86_400);
        let mut said = String::new();
        if year == this_year {
            let days = local.div_euclid(86_400);
            said += &format!("{} ", DAYS[(days.rem_euclid(7) as usize + 4) % 7]);
        }
        if !hide_date {
            said += &format!("{} {day} ", MONTHS[month as usize - 1]);
        }
        match year == this_year {
            true => said += &format!("{:02}:{:02}", of_day / 3600, of_day / 60 % 60),
            false => said.truncate(said.trim_end().len()),
        }
        if year != this_year {
            said += &format!(" {year}");
        }
        if !hide_zone {
            said += &format!(" {zone:+05}");
        }
        Some(said)
    }

    /// The date in the zone the ident carries: `d` as git prints dates,
    /// `D` as mail does, `i` and `I` as ISO 8601 does, `s` the day alone.
    pub(crate) fn date(&self, style: u8) -> Option<String> {
        let seconds = self.seconds()?;
        let (zone, _, east) = self.east()?;
        let local = seconds + east * 60;
        let (days, of_day) = (local.div_euclid(86_400), local.rem_euclid(86_400));
        let (year, month, day) = alt_os::zone::civil_from_days(days);
        let (h, m, s) = (of_day / 3600, of_day / 60 % 60, of_day % 60);
        let week_day = DAYS[(days.rem_euclid(7) as usize + 4) % 7];
        let named = MONTHS[month as usize - 1];
        Some(match style {
            b'd' => format!("{week_day} {named} {day} {h:02}:{m:02}:{s:02} {year} {zone}"),
            b'D' => format!("{week_day}, {day} {named} {year} {h:02}:{m:02}:{s:02} {zone}"),
            b'i' => format!("{year}-{month:02}-{day:02} {h:02}:{m:02}:{s:02} {zone}"),
            b'I' if east == 0 => format!("{year}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z"),
            b'I' => format!(
                "{year}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}{}:{}",
                &zone[..3],
                &zone[3..]
            ),
            _ => format!("{year}-{month:02}-{day:02}"),
        })
    }
}

/// How long before `now` the moment `then` was, in git's words.
pub(crate) fn relative(then: i64, now: i64) -> String {
    if now < then {
        return "in the future".to_owned();
    }
    let ago = |count: i64, unit: &str| {
        let plural = if count == 1 { "" } else { "s" };
        format!("{count} {unit}{plural} ago")
    };
    let seconds = now - then;
    if seconds < 90 {
        return ago(seconds, "second");
    }
    let minutes = (seconds + 30) / 60;
    if minutes < 90 {
        return ago(minutes, "minute");
    }
    let hours = (minutes + 30) / 60;
    if hours < 36 {
        return ago(hours, "hour");
    }
    let days = (hours + 12) / 24;
    match days {
        ..14 => ago(days, "day"),
        14..70 => ago((days + 3) / 7, "week"),
        70..365 => ago((days + 15) / 30, "month"),
        365..1825 => {
            let months = (days * 12 * 2 + 365) / (365 * 2);
            let (years, months) = (months / 12, months % 12);
            match months {
                0 => ago(years, "year"),
                _ => {
                    let plural = if years == 1 { "" } else { "s" };
                    format!("{years} year{plural}, {}", ago(months, "month"))
                }
            }
        }
        _ => ago((days + 183) / 365, "year"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_ago_is_told_in_the_unit_that_fits() {
        let day = 86_400;
        let cases = [
            (0, "0 seconds ago"),
            (1, "1 second ago"),
            (89, "89 seconds ago"),
            (90, "2 minutes ago"),
            (89 * 60, "89 minutes ago"),
            (2 * 3600, "2 hours ago"),
            (36 * 3600, "2 days ago"),
            (13 * day, "13 days ago"),
            (14 * day, "2 weeks ago"),
            (70 * day, "2 months ago"),
            (365 * day, "1 year ago"),
            (400 * day, "1 year, 1 month ago"),
            (800 * day, "2 years, 2 months ago"),
            (1825 * day, "5 years ago"),
            (-5, "in the future"),
        ];
        for (ago, wanted) in cases {
            assert_eq!(relative(1_700_000_000 - ago, 1_700_000_000), wanted);
        }
    }

    #[test]
    fn a_human_date_has_less_the_nearer_it_is() {
        let now = 1_700_000_000; // Tue Nov 14 22:13:20 2023 UTC
        let clock = Clock { now, east: 0 };
        let human = |ago: i64, zone: &str| {
            let line = format!("A <a@e> {} {zone}", now - ago);
            Ident::of(line.as_bytes()).human(&clock).unwrap()
        };
        assert_eq!(human(3600, "+0000"), "60 minutes ago");
        assert_eq!(human(2 * 86_400, "+0000"), "Sun 22:13");
        assert_eq!(human(2 * 86_400, "+0100"), "Sun 23:13 +0100");
        assert_eq!(human(10 * 86_400, "+0000"), "Sat Nov 4 22:13");
        assert_eq!(human(400 * 86_400, "+0000"), "Oct 10 2022");
    }
}
