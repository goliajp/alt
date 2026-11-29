//! What changed between two versions of a file, as a page shows it. The page
//! of a commit and the review of a request compare through this one function
//! and write what it found the same way.
use alt_server_store::Result;

/// the lines of context around what changed
const CONTEXT: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, alt_json::ToJson)]
pub struct Hunk {
    /// the line of each version the hunk begins at, counted from one
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    /// the line above the hunk that says what it is part of, where there is one
    pub section: Option<String>,
    /// each line after a blank where both versions have it, a `-` where the
    /// old one alone does and a `+` where the new one alone does, without its
    /// line end
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, alt_json::ToJson)]
pub struct Compared {
    /// one of the versions is no text: no lines are told of it
    pub binary: bool,
    /// lines the new version alone has, and lines the old one alone has
    pub additions: u64,
    pub deletions: u64,
    /// the last line of that version does not end in a line end
    pub before_unterminated: bool,
    pub after_unterminated: bool,
    pub hunks: Vec<Hunk>,
    /// how many lines of the hunks were given up to here, where more follow
    pub hunks_next: Option<String>,
}

impl Compared {
    /// what is told of a file one version of which is no text
    pub fn binary() -> Self {
        Compared {
            binary: true,
            ..Compared::default()
        }
    }
}

fn text(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\n").unwrap_or(line)
}

/// The lines two versions have between them where they are compared at all,
/// and the lines the versions of all the files of one answer have. Comparing
/// goes by the lines: two versions with nothing in common and few lines that
/// differ take two millionths of a second a line, and more past these.
pub const LINES: u64 = 100_000;
pub const ANSWER_LINES: u64 = 400_000;

/// the lines two versions have between them, one that does not end its last counted too
pub fn lines(before: Option<&[u8]>, after: Option<&[u8]>) -> u64 {
    let lines = |version: Option<&[u8]>| {
        version.map_or(0, |bytes| {
            bytes.iter().filter(|b| **b == b'\n').count() as u64 + 1
        })
    };
    lines(before) + lines(after)
}

/// what is told of the hunks of a file so far, and within what
struct Telling {
    told: usize,
    written: usize,
    most: (usize, usize),
    /// how many lines were told up to where the telling ended, once it has
    next: Option<String>,
}
impl Telling {
    /// The lines of `hunk` after its first `skipped`, as far as there is room:
    /// a hunk of them that says the lines it begins at. `before` lines of the
    /// hunks were gone through before this one.
    fn part(&mut self, hunk: &alt_diff::Hunk, before: usize, skipped: usize) -> Result<Hunk> {
        let gone = |tags: &[u8]| {
            let within = |line: &&(u8, Vec<u8>)| tags.contains(&line.0);
            hunk.lines[..skipped].iter().filter(within).count() as u64
        };
        let mut part = Hunk {
            old_start: hunk.old_start as u64 + gone(b" -"),
            old_lines: 0,
            new_start: hunk.new_start as u64 + gone(b" +"),
            new_lines: 0,
            section: (hunk.section.as_deref())
                .map(|section| String::from_utf8_lossy(section).into_owned()),
            lines: Vec::new(),
        };
        for (at, (tag, line)) in hunk.lines.iter().enumerate().skip(skipped) {
            let line = lossy(text(line), *tag);
            self.written += alt_json::to_vec(&line)?.len() + 1;
            if self.told == self.most.0 || (self.written > self.most.1 && self.told > 0) {
                self.next = Some((before + at).to_string());
                break;
            }
            self.told += 1;
            part.old_lines += u64::from(*tag != b'+');
            part.new_lines += u64::from(*tag != b'-');
            part.lines.push(line);
        }
        Ok(part)
    }
}

/// What changed from `before` to `after`, a version that is not there counted
/// as an empty one. All of it is counted. Of the lines of its hunks those
/// after the first `given` are told, until `lines` of them are told or what is
/// written of them is past `bound`; one line is told whatever it takes. A hunk
/// that begins part of the way down says the lines it begins at.
pub fn compare(
    before: Option<&[u8]>,
    after: Option<&[u8]>,
    given: usize,
    most: (usize, usize),
) -> Result<Compared> {
    let (old, new) = (before.unwrap_or_default(), after.unwrap_or_default());
    if alt_diff::is_binary(old) || alt_diff::is_binary(new) {
        return Ok(Compared::binary());
    }
    let mut compared = Compared {
        before_unterminated: !old.is_empty() && !old.ends_with(b"\n"),
        after_unterminated: !new.is_empty() && !new.ends_with(b"\n"),
        ..Compared::default()
    };
    let mut telling = Telling {
        told: 0,
        written: 0,
        most,
        next: None,
    };
    let mut seen = 0;
    for hunk in alt_diff::hunks(old, new, CONTEXT) {
        let count = |tag: u8| hunk.lines.iter().filter(|line| line.0 == tag).count() as u64;
        compared.additions += count(b'+');
        compared.deletions += count(b'-');
        let skipped = given.saturating_sub(seen).min(hunk.lines.len());
        seen += hunk.lines.len();
        if skipped == hunk.lines.len() || telling.next.is_some() {
            continue;
        }
        let part = telling.part(&hunk, seen - hunk.lines.len(), skipped)?;
        if !part.lines.is_empty() {
            compared.hunks.push(part);
        }
    }
    compared.hunks_next = telling.next;
    Ok(compared)
}

/// `line` after `tag`, what is no text in it written as the mark of that
fn lossy(line: &[u8], tag: u8) -> String {
    let mut told = String::with_capacity(line.len() + 1);
    told.push(char::from(tag));
    told.push_str(&String::from_utf8_lossy(line));
    told
}

/// what became of a file that is there before, after, or both
pub fn kind(before: bool, after: bool) -> &'static str {
    match (before, after) {
        (false, _) => "added",
        (_, false) => "deleted",
        _ => "modified",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(lines: std::ops::Range<u32>) -> Vec<u8> {
        lines
            .map(|n| format!("line {n}\n"))
            .collect::<String>()
            .into()
    }

    #[test]
    fn what_changed_is_told_in_hunks_with_the_lines_they_begin_at() {
        let old = numbered(1..21);
        let mut new = String::from_utf8(old.clone()).unwrap();
        new = new.replace("line 10\n", "line ten\nand more\n");
        new.push_str("no end");
        let all = (usize::MAX, usize::MAX);
        let compared = compare(Some(&old), Some(new.as_bytes()), 0, all).unwrap();
        assert_eq!((compared.additions, compared.deletions), (3, 1));
        assert!(!compared.binary && !compared.before_unterminated && compared.after_unterminated);
        assert_eq!(compared.hunks_next, None);
        let first = &compared.hunks[0];
        assert_eq!(
            (
                first.old_start,
                first.old_lines,
                first.new_start,
                first.new_lines
            ),
            (7, 7, 7, 8)
        );
        assert_eq!(first.section.as_deref(), Some("line 6"));
        assert_eq!(
            first.lines,
            [
                " line 7",
                " line 8",
                " line 9",
                "-line 10",
                "+line ten",
                "+and more",
                " line 11",
                " line 12",
                " line 13"
            ]
        );
        let last = &compared.hunks[1];
        assert_eq!((last.old_start, last.old_lines), (18, 3));
        assert_eq!((last.new_start, last.new_lines), (19, 4));
        assert_eq!(last.lines.last().unwrap(), "+no end");

        // the same hunks four lines at a time: each part says where it begins,
        // and the parts together are the lines of the whole
        let (mut given, mut lines, mut parts) = (0, Vec::new(), Vec::new());
        loop {
            let part = compare(Some(&old), Some(new.as_bytes()), given, (4, usize::MAX)).unwrap();
            assert_eq!((part.additions, part.deletions), (3, 1));
            lines.extend(part.hunks.iter().flat_map(|hunk| hunk.lines.clone()));
            parts.extend(
                part.hunks
                    .iter()
                    .map(|hunk| (hunk.old_start, hunk.new_start)),
            );
            match part.hunks_next {
                Some(next) => given = next.parse().unwrap(),
                None => break,
            }
        }
        let whole: Vec<String> = (compared.hunks.iter())
            .flat_map(|hunk| hunk.lines.clone())
            .collect();
        assert_eq!(lines, whole);
        // the second part begins after three lines both have and one the old has;
        // the third goes on into the second hunk, and the last begins inside it
        assert_eq!(parts, [(7, 7), (11, 10), (13, 14), (18, 19), (21, 22)]);
        // a bound on what is written ends a part as a count of lines does, after one line at least
        let part = compare(Some(&old), Some(new.as_bytes()), 0, (usize::MAX, 1)).unwrap();
        assert_eq!(part.hunks[0].lines, [" line 7"]);
        assert_eq!(part.hunks_next.as_deref(), Some("1"));
    }

    #[test]
    fn a_version_that_is_not_there_is_empty_and_one_that_is_no_text_is_not_compared() {
        let all = (usize::MAX, usize::MAX);
        let added = compare(None, Some(b"a\nb\n"), 0, all).unwrap();
        assert_eq!((added.additions, added.deletions), (2, 0));
        assert_eq!(added.hunks[0].lines, ["+a", "+b"]);
        assert_eq!((added.hunks[0].old_start, added.hunks[0].new_start), (1, 1));
        let binary = compare(Some(b"a\n"), Some(b"a\0b"), 0, all).unwrap();
        assert!(binary.binary && binary.hunks.is_empty());
        assert_eq!((binary.additions, binary.deletions), (0, 0));
        // bytes that are no text are told by the mark of that
        let latin = compare(None, Some(b"caf\xe9\n"), 0, all).unwrap();
        assert_eq!(latin.hunks[0].lines, ["+caf\u{fffd}"]);
        assert_eq!(
            compare(Some(b"same\n"), Some(b"same\n"), 0, all).unwrap(),
            Compared::default()
        );
        assert_eq!(
            (kind(false, true), kind(true, false), kind(true, true)),
            ("added", "deleted", "modified")
        );
    }
}
