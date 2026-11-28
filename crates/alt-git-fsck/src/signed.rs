//! What `git fsck` refuses in the lines a commit or a tag is signed with: an
//! `author`, `committer` or `tagger` line that is not a name, an address in
//! angle brackets, a date and a zone, each after one space. Every tool reads
//! such a line its own way, and so whose the object is.

const BEFORE_EMAIL: &str =
    "missingNameBeforeEmail: invalid author/committer line - missing space before email";
const NAME: &str = "badName: invalid author/committer line - bad name";
const NO_EMAIL: &str = "missingEmail: invalid author/committer line - missing email";
const SPACE_BEFORE_EMAIL: &str =
    "missingSpaceBeforeEmail: invalid author/committer line - missing space before email";
const EMAIL: &str = "badEmail: invalid author/committer line - bad email";
const SPACE_BEFORE_DATE: &str =
    "missingSpaceBeforeDate: invalid author/committer line - missing space before date";
const DATE: &str = "badDate: invalid author/committer line - bad date";
const PADDED: &str = "zeroPaddedDate: invalid author/committer line - zero-padded date";
const OVERFLOW: &str =
    "badDateOverflow: invalid author/committer line - date causes integer overflow";
const ZONE: &str = "badTimezone: invalid author/committer line - bad time zone";
const NUL: &str = "nulInHeader: unterminated header: NUL in a header";
const AUTHORS: &str = "multipleAuthors: invalid format - multiple 'author' lines";
/// Git takes a second line of these: which of the two a tool reads is its own choice
const COMMITTERS: &str = "multipleCommitters: invalid format - multiple 'committer' lines";
const TAGGERS: &str = "multipleTaggers: invalid format - multiple 'tagger' lines";

/// What `git fsck` says of `line`, what follows `author `, `committer ` or
/// `tagger ` up to the end of the line, where it refuses it.
pub fn ident_fault(line: &[u8]) -> Option<&'static str> {
    // the line ends as Git has it end
    let at = |index: usize| line.get(index).copied().unwrap_or(b'\n');
    let bracket = |from: usize| {
        let found = (line.iter().skip(from)).position(|byte| matches!(byte, b'<' | b'>' | b'\n'));
        from + found.unwrap_or(line.len().saturating_sub(from))
    };
    if at(0) == b'<' {
        return Some(BEFORE_EMAIL);
    }
    let open = bracket(0);
    match at(open) {
        b'<' if line[open - 1] == b' ' => {}
        b'<' => return Some(SPACE_BEFORE_EMAIL),
        b'>' => return Some(NAME),
        _ => return Some(NO_EMAIL),
    }
    let close = bracket(open + 1);
    if at(close) != b'>' {
        return Some(EMAIL);
    }
    if at(close + 1) != b' ' {
        return Some(SPACE_BEFORE_DATE);
    }
    let mut date = close + 2;
    while matches!(at(date), b' ' | b'\t') {
        date += 1;
    }
    if !at(date).is_ascii_digit() {
        return Some(DATE);
    }
    if at(date) == b'0' && at(date + 1) != b' ' {
        return Some(PADDED);
    }
    let mut end = date;
    let mut seconds = Some(0i64);
    while at(end).is_ascii_digit() {
        let digit = i64::from(at(end) - b'0');
        seconds = seconds.and_then(|seconds| seconds.checked_mul(10)?.checked_add(digit));
        end += 1;
    }
    if seconds.is_none() {
        return Some(OVERFLOW);
    }
    if at(end) != b' ' {
        return Some(DATE);
    }
    let zone = end + 1;
    let digits = (zone + 1..zone + 5).all(|index| at(index).is_ascii_digit());
    if !matches!(at(zone), b'+' | b'-') || !digits || at(zone + 5) != b'\n' {
        return Some(ZONE);
    }
    None
}

/// What `git fsck` refuses first in the lines the commit `object`, or the tag
/// where `tag`, is signed with: a NUL among its headers, or a line of them
/// that says who and is not as Git writes one. A second line of a committer
/// or of a tagger is refused as Git refuses a second of an author.
pub fn signed_fault(tag: bool, object: &[u8]) -> Option<&'static str> {
    let headers =
        (object.windows(2).position(|pair| pair == b"\n\n")).map_or(object, |end| &object[..end]);
    if headers.contains(&0) {
        return Some(NUL);
    }
    let names: &[(&[u8], &str)] = match tag {
        true => &[(b"tagger ", TAGGERS)],
        false => &[(b"author ", AUTHORS), (b"committer ", COMMITTERS)],
    };
    let mut seen = [false; 2];
    for line in headers.split(|byte| *byte == b'\n') {
        for (index, (name, twice)) in names.iter().enumerate() {
            let Some(line) = line.strip_prefix(*name) else {
                continue;
            };
            if std::mem::replace(&mut seen[index], true) {
                return Some(twice);
            }
            if let Some(why) = ident_fault(line) {
                return Some(why);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_refused_for_the_first_part_of_it_git_fsck_refuses() {
        let said =
            |line: &str| ident_fault(line.as_bytes()).map(|why| why.split(':').next().unwrap());
        for fine in [
            "A U Thor <a@example.com> 1700000000 +0900",
            " <a@example.com> 0 -0930",
            "A <> 7 +0000",
            "A < a@example.com >  \t9223372036854775807 +0000",
        ] {
            assert_eq!(said(fine), None, "{fine}");
        }
        for (line, why) in [
            ("<a@example.com> 7 +0000", "missingNameBeforeEmail"),
            ("A >B <a@example.com> 7 +0000", "badName"),
            ("A U Thor 7 +0000", "missingEmail"),
            ("", "missingEmail"),
            ("A<a@example.com> 7 +0000", "missingSpaceBeforeEmail"),
            ("A\t<a@example.com> 7 +0000", "missingSpaceBeforeEmail"),
            ("A <B <a@example.com> 7 +0000", "badEmail"),
            ("A <a@example.com 7 +0000", "badEmail"),
            ("A <a>b@example.com> 7 +0000", "missingSpaceBeforeDate"),
            ("A <a@example.com>", "missingSpaceBeforeDate"),
            ("A <a@example.com>\t7 +0000", "missingSpaceBeforeDate"),
            ("A <first@example.com> <a@example.com> 7 +0000", "badDate"),
            ("A <a@example.com> ", "badDate"),
            ("A <a@example.com> \r7 +0000", "badDate"),
            ("A <a@example.com> -5 +0000", "badDate"),
            ("A <a@example.com> 17x +0000", "badDate"),
            ("A <a@example.com> 7", "badDate"),
            ("A <a@example.com> 7\t+0000", "badDate"),
            ("A <a@example.com> 0123 +0000", "zeroPaddedDate"),
            (
                "A <a@example.com> 9223372036854775808 +0000",
                "badDateOverflow",
            ),
            ("A <a@example.com> 7 0000", "badTimezone"),
            ("A <a@example.com> 7 +900", "badTimezone"),
            ("A <a@example.com> 7 +09000", "badTimezone"),
            ("A <a@example.com> 7 +0a00", "badTimezone"),
            ("A <a@example.com> 7  +0000", "badTimezone"),
            ("A <a@example.com> 7 +0000 junk", "badTimezone"),
            ("A <a@example.com> 7 +0000\r", "badTimezone"),
        ] {
            assert_eq!(said(line), Some(why), "{line}");
        }
    }

    #[test]
    fn the_lines_of_a_commit_and_of_a_tag_that_say_who_are_each_held_to_it() {
        let fine = "A <a@example.com> 7 +0000";
        let commit = |author: &str, committer: &str| {
            format!("tree 1\nparent 2\nauthor {author}\ncommitter {committer}\n\nauthor <b> x\n")
        };
        let said = |tag, object: &str| signed_fault(tag, object.as_bytes());
        assert_eq!(said(false, &commit(fine, fine)), None);
        assert_eq!(
            said(false, &commit("A <a@example.com>", fine)),
            Some(SPACE_BEFORE_DATE)
        );
        assert_eq!(said(false, &commit(fine, "A <a> <b> 7 +0000")), Some(DATE));
        // a line of the headers, wherever among them, and no second of a kind
        let late = format!("tree 1\nencoding x\ncommitter A\nauthor {fine}\n\n");
        assert_eq!(said(false, &late), Some(NO_EMAIL));
        let twice = |name: &str| {
            let commit = format!("tree 1\nauthor {fine}\ncommitter {fine}\n{name} {fine}\n\n");
            signed_fault(false, commit.as_bytes())
        };
        assert_eq!(twice("author"), Some(AUTHORS));
        assert_eq!(twice("committer"), Some(COMMITTERS));
        assert_eq!(twice("tagger"), None);
        assert_eq!(
            said(false, &commit("A\0 <a@example.com> 7 +0000", fine)),
            Some(NUL)
        );
        assert_eq!(said(false, &format!("{}\0", commit(fine, fine))), None);
        // a tag is held to its tagger, and need have none
        let tag = |tagger: &str| format!("object 1\ntype commit\ntag t\n{tagger}\nwritten\n");
        assert_eq!(said(true, &tag("")), None);
        assert_eq!(said(true, &tag(&format!("tagger {fine}\n"))), None);
        assert_eq!(
            said(true, &tag("tagger A <a@example.com> 07 +0000\n")),
            Some(PADDED)
        );
        assert_eq!(said(true, &tag("author A\n")), None);
        let twice = format!("tagger {fine}\ntagger {fine}\n");
        assert_eq!(said(true, &tag(&twice)), Some(TAGGERS));
    }
}
