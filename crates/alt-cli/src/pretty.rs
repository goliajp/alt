//! A commit laid out by a format of the user's: `--format=<format>` and
//! `--pretty=format:<format>`, with git's placeholders.

use alt_bytes::ByteSlice;
use alt_git_codec::ObjectId;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// How a log lays its commits out.
pub(crate) enum Layout {
    Oneline,
    Raw,
    User(Format),
}

/// A format with placeholders.
pub(crate) struct Format {
    template: Vec<u8>,
    /// `format:` sets commits apart with a newline; `tformat:` and
    /// `--format` end each with one
    pub(crate) separates: bool,
}

impl Layout {
    /// What `--pretty=<pretty>` asks for; `--format=<format>` is
    /// `--pretty=tformat:<format>`.
    pub(crate) fn of(pretty: &str, format: Option<&str>) -> Res<Layout> {
        let user = |template: &str, separates| {
            Layout::User(Format {
                template: template.as_bytes().to_vec(),
                separates,
            })
        };
        if let Some(format) = format {
            return Ok(user(format, false));
        }
        Ok(match pretty {
            "oneline" => Layout::Oneline,
            "raw" => Layout::Raw,
            _ => match (
                pretty.strip_prefix("format:"),
                pretty.strip_prefix("tformat:"),
            ) {
                (Some(template), _) => user(template, true),
                (_, Some(template)) => user(template, false),
                _ if pretty.contains('%') => user(pretty, false),
                _ => {
                    let said = format!(
                        "unsupported --pretty={pretty} (supported: raw, oneline, format:<format>)"
                    );
                    return Err(said.into());
                }
            },
        })
    }
}

/// A commit as a format reads it.
pub(crate) struct Shown<'a> {
    pub(crate) oid: &'a ObjectId,
    /// the object, its message in the encoding of the output
    pub(crate) payload: &'a [u8],
    /// the message a note puts in place of the commit's own
    pub(crate) note: Option<&'a str>,
    /// an id cut short
    pub(crate) short: &'a dyn Fn(&str) -> Res<String>,
}

impl Format {
    pub(crate) fn is_empty(&self) -> bool {
        self.template.is_empty()
    }

    /// The format with each placeholder filled in from `commit`. A
    /// placeholder that is not known stays as it is written, as in git.
    pub(crate) fn expand(&self, out: &mut Vec<u8>, commit: &Shown) -> Res<()> {
        let (headers, own) = match commit.payload.find(b"\n\n") {
            Some(at) => (&commit.payload[..at], &commit.payload[at + 2..]),
            None => (commit.payload, &[][..]),
        };
        let message = commit.note.map_or(own, str::as_bytes);
        let header = |name: &[u8]| {
            let mut lines = headers.lines();
            lines.find_map(move |line| line.strip_prefix(name)?.strip_prefix(b" "))
        };
        let parents = || {
            let lines = headers.lines();
            lines.filter_map(|line| line.strip_prefix(b"parent "))
        };
        let mut rest = &self.template[..];
        while let Some(at) = rest.find_byte(b'%') {
            out.extend_from_slice(&rest[..at]);
            rest = &rest[at + 1..];
            let taken = match rest {
                [b'n', ..] => (1, out.push(b'\n')).0,
                [b'%', ..] => (1, out.push(b'%')).0,
                [b'x', high, low, ..] => match hex(*high).zip(hex(*low)) {
                    Some((high, low)) => (3, out.push(high << 4 | low)).0,
                    None => 0,
                },
                [b'H', ..] => (1, out.extend_from_slice(commit.oid.to_string().as_bytes())).0,
                [b'h', ..] => {
                    out.extend_from_slice((commit.short)(&commit.oid.to_string())?.as_bytes());
                    1
                }
                [b'T', ..] => {
                    (
                        1,
                        out.extend_from_slice(header(b"tree").unwrap_or_default()),
                    )
                        .0
                }
                [b't', ..] => {
                    let tree = header(b"tree").unwrap_or_default().to_str_lossy();
                    out.extend_from_slice((commit.short)(&tree)?.as_bytes());
                    1
                }
                [b'P', ..] => (1, out.extend_from_slice(&bstr_join(parents()))).0,
                [b'p', ..] => {
                    let mut short = Vec::new();
                    for parent in parents() {
                        short.push((commit.short)(&parent.to_str_lossy())?.into_bytes());
                    }
                    out.extend_from_slice(&bstr_join(short.iter().map(Vec::as_slice)));
                    1
                }
                [who @ (b'a' | b'c'), what, ..] => {
                    let name: &[u8] = if *who == b'a' {
                        b"author"
                    } else {
                        b"committer"
                    };
                    let ident = Ident::of(header(name).unwrap_or_default());
                    match ident.write(out, *what) {
                        true => 2,
                        false => 0,
                    }
                }
                [b's', ..] => (1, out.extend_from_slice(&subject(message).0)).0,
                [b'b', ..] => (1, out.extend_from_slice(subject(message).1)).0,
                [b'B', ..] => (1, out.extend_from_slice(message)).0,
                _ => 0,
            };
            if taken == 0 {
                out.push(b'%');
            }
            rest = &rest[taken..];
        }
        out.extend_from_slice(rest);
        Ok(())
    }
}

fn hex(digit: u8) -> Option<u8> {
    (digit as char).to_digit(16).map(|value| value as u8)
}

fn bstr_join<'a>(parts: impl Iterator<Item = &'a [u8]>) -> Vec<u8> {
    parts.collect::<Vec<_>>().join(&b' ')
}

/// A line that is empty or of white space only.
fn blank(line: &[u8]) -> bool {
    line.trim_end().is_empty()
}

/// Takes the first line of `rest` off it, its newline with it.
fn next_line<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let text = *rest;
    if text.is_empty() {
        return None;
    }
    let end = text.find_byte(b'\n').map_or(text.len(), |at| at + 1);
    *rest = &text[end..];
    Some(&text[..end])
}

/// The subject of a message, its first paragraph on one line, and the
/// body, what follows the blank lines after it.
pub(crate) fn subject(message: &[u8]) -> (Vec<u8>, &[u8]) {
    let mut subject = Vec::new();
    let mut rest = message;
    let mut at = rest;
    // blank lines before the subject are not of it
    while let Some(line) = next_line(&mut at) {
        if !blank(line) {
            break;
        }
        rest = at;
    }
    at = rest;
    while let Some(line) = next_line(&mut at) {
        if blank(line) {
            break;
        }
        if !subject.is_empty() {
            subject.push(b' ');
        }
        subject.extend_from_slice(line.trim_end());
        rest = at;
    }
    at = rest;
    while let Some(line) = next_line(&mut at) {
        if !blank(line) {
            break;
        }
        rest = at;
    }
    (subject, rest)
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

    /// The part of the ident the letter `what` of a placeholder names;
    /// `false` where it names none.
    pub(crate) fn write(&self, out: &mut Vec<u8>, what: u8) -> bool {
        match what {
            b'n' | b'N' => out.extend_from_slice(self.name),
            b'e' | b'E' => out.extend_from_slice(self.email),
            b't' => out.extend_from_slice(self.seconds),
            b'd' | b'D' | b'i' | b'I' | b's' => {
                if let Some(date) = self.date(what) {
                    out.extend_from_slice(date.as_bytes());
                }
            }
            _ => return false,
        }
        true
    }

    /// The date in the zone the ident carries: `d` as git prints dates,
    /// `D` as mail does, `i` and `I` as ISO 8601 does, `s` the day alone.
    pub(crate) fn date(&self, style: u8) -> Option<String> {
        let seconds = self.seconds()?;
        let zone = self.zone.to_str().ok()?;
        let (sign, digits) = match zone.split_at_checked(1)? {
            ("-", digits) => (-1, digits),
            ("+", digits) => (1, digits),
            _ => return None,
        };
        let digits: i64 = digits.parse().ok()?;
        let east = sign * (digits / 100 * 60 + digits % 100);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(template: &str, payload: &[u8]) -> String {
        let oid: ObjectId = "0123456789abcdef0123456789abcdef01234567".parse().unwrap();
        let Layout::User(format) = Layout::of("oneline", Some(template)).unwrap() else {
            unreachable!()
        };
        let mut out = Vec::new();
        let commit = Shown {
            oid: &oid,
            payload,
            note: None,
            short: &|id| Ok(id[..7].to_owned()),
        };
        format.expand(&mut out, &commit).unwrap();
        String::from_utf8(out).unwrap()
    }

    const COMMIT: &[u8] = b"tree aaaaaaaaaabbbbbbbbbbccccccccccdddddddddd\n\
parent 1111111111222222222233333333334444444444\n\
parent 5555555555666666666677777777778888888888\n\
author A U Thor <a@e.x> 1700000120 +0900\n\
committer C O Mitter <c@e.x> 1699999999 -0330\n\
\n\
\n  \nfirst  \nline\n\n\nbody one\n\nbody two\n";

    #[test]
    fn placeholders_are_filled_in_and_the_rest_stays() {
        assert_eq!(
            filled("%H %h|%T %t|%P|%p", COMMIT),
            "0123456789abcdef0123456789abcdef01234567 0123456|\
             aaaaaaaaaabbbbbbbbbbccccccccccdddddddddd aaaaaaa|\
             1111111111222222222233333333334444444444 5555555555666666666677777777778888888888|\
             1111111 5555555"
        );
        assert_eq!(
            filled("%an <%ae> %at|%cn <%ce> %ct", COMMIT),
            "A U Thor <a@e.x> 1700000120|C O Mitter <c@e.x> 1699999999"
        );
        assert_eq!(
            filled("[%s][%b]", COMMIT),
            "[first line][body one\n\nbody two\n]"
        );
        assert_eq!(
            filled("%B", COMMIT),
            "\n  \nfirst  \nline\n\n\nbody one\n\nbody two\n"
        );
        assert_eq!(
            filled("a%nb%%c%x41%x1f%xzz%Q%", COMMIT),
            "a\nb%cA\x1f%xzz%Q%"
        );
        assert_eq!(filled("%az%cq", COMMIT), "%az%cq");
    }

    #[test]
    fn dates_are_in_the_zone_the_commit_carries() {
        assert_eq!(filled("%ad", COMMIT), "Wed Nov 15 07:15:20 2023 +0900");
        assert_eq!(filled("%aD", COMMIT), "Wed, 15 Nov 2023 07:15:20 +0900");
        assert_eq!(filled("%ai", COMMIT), "2023-11-15 07:15:20 +0900");
        assert_eq!(filled("%aI", COMMIT), "2023-11-15T07:15:20+09:00");
        assert_eq!(filled("%as", COMMIT), "2023-11-15");
        assert_eq!(filled("%cd", COMMIT), "Tue Nov 14 18:43:19 2023 -0330");
        assert_eq!(filled("%cI", COMMIT), "2023-11-14T18:43:19-03:30");
    }

    #[test]
    fn a_layout_is_named_or_given_as_a_format() {
        let separates = |pretty, format| match Layout::of(pretty, format).unwrap() {
            Layout::User(format) => Some(format.separates),
            _ => None,
        };
        assert_eq!(separates("oneline", None), None);
        assert_eq!(separates("raw", None), None);
        assert_eq!(separates("format:%h", None), Some(true));
        assert_eq!(separates("tformat:%h", None), Some(false));
        assert_eq!(separates("%h", None), Some(false));
        assert_eq!(separates("oneline", Some("")), Some(false));
        assert!(Layout::of("medium", None).is_err());
    }
}
