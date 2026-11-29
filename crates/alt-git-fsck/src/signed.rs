//! What `git fsck` refuses in the lines a commit or a tag is signed with: an
//! `author`, `committer` or `tagger` line that is not a name, an address in
//! angle brackets, a date and a zone, each after one space, and a commit or a
//! tag without a line Git requires of it where Git looks for it. Every tool
//! reads such an object its own way, and so whose it is.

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
const UNTERMINATED: &str = "unterminatedHeader: unterminated header";
const NO_TREE: &str = "missingTree: invalid format - expected 'tree' line";
const NO_AUTHOR: &str = "missingAuthor: invalid format - expected 'author' line";
const NO_COMMITTER: &str = "missingCommitter: invalid format - expected 'committer' line";
const NO_OBJECT: &str = "missingObject: invalid format - expected 'object' line";
const NO_TYPE: &str = "missingTypeEntry: invalid format - expected 'type' line";
const NO_TAG: &str = "missingTagEntry: invalid format - expected 'tag' line";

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
/// where `tag`, is signed with: a NUL among its headers, headers that do not
/// end, a line Git requires that is not where Git looks for it (the tree, the
/// parents, one author and the committer of a commit, in this order; the
/// object, the type and the name of a tag), or a line of them that says who
/// and is not as Git writes one. A tag need have no tagger. A second line of
/// a committer or of a tagger is refused as Git refuses a second of an author.
pub fn signed_fault(tag: bool, object: &[u8]) -> Option<&'static str> {
    let end = object.windows(2).position(|pair| pair == b"\n\n");
    let headers = end.map_or(object, |end| &object[..end]);
    if headers.contains(&0) {
        return Some(NUL);
    }
    if end.is_none() && object.last() != Some(&b'\n') {
        return Some(UNTERMINATED);
    }
    let lines: Vec<&[u8]> = headers.split(|byte| *byte == b'\n').collect();
    match tag {
        true => tag_fault(&mut &lines[..]),
        false => commit_fault(&mut &lines[..]),
    }
}

type Lines<'a, 'b, 'c> = &'c mut &'b [&'a [u8]];

/// what follows `name` in the next of `lines`, where that line begins with it
fn next<'a>(lines: Lines<'a, '_, '_>, name: &[u8]) -> Option<&'a [u8]> {
    let (line, rest) = lines.split_first()?;
    let line = line.strip_prefix(name)?;
    *lines = rest;
    Some(line)
}

fn commit_fault(lines: Lines<'_, '_, '_>) -> Option<&'static str> {
    if next(lines, b"tree ").is_none() {
        return Some(NO_TREE);
    }
    while next(lines, b"parent ").is_some() {}
    let mut authors = 0;
    while let Some(line) = next(lines, b"author ") {
        if let Some(why) = ident_fault(line) {
            return Some(why);
        }
        authors += 1;
    }
    match authors {
        0 => return Some(NO_AUTHOR),
        1 => {}
        _ => return Some(AUTHORS),
    }
    let Some(line) = next(lines, b"committer ") else {
        return Some(NO_COMMITTER);
    };
    if let Some(why) = ident_fault(line) {
        return Some(why);
    }
    // Git looks no further, and reads the last line of a kind
    lines.iter().find_map(|line| match line {
        line if line.starts_with(b"author ") => Some(AUTHORS),
        line if line.starts_with(b"committer ") => Some(COMMITTERS),
        _ => None,
    })
}

fn tag_fault(lines: Lines<'_, '_, '_>) -> Option<&'static str> {
    for (name, missing) in [
        (&b"object "[..], NO_OBJECT),
        (b"type ", NO_TYPE),
        (b"tag ", NO_TAG),
    ] {
        if next(lines, name).is_none() {
            return Some(missing);
        }
    }
    // Git's fsck looks for a tagger right after the name alone; what shows who
    // tagged (for-each-ref, show) reads the line wherever it is among the headers,
    // as the rules over addresses do, so it is held to it wherever it is
    let mut seen = false;
    for line in lines.iter() {
        let Some(line) = line.strip_prefix(b"tagger ") else {
            continue;
        };
        if std::mem::replace(&mut seen, true) {
            return Some(TAGGERS);
        }
        if let Some(why) = ident_fault(line) {
            return Some(why);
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

    const FINE: &str = "A <a@example.com> 7 +0000";

    fn said(tag: bool, object: &str) -> Option<&'static str> {
        signed_fault(tag, object.as_bytes())
    }

    #[test]
    fn the_lines_of_a_commit_that_say_who_are_each_held_to_it() {
        let commit = |author: &str, committer: &str| {
            format!("tree 1\nparent 2\nauthor {author}\ncommitter {committer}\n\nauthor <b> x\n")
        };
        assert_eq!(said(false, &commit(FINE, FINE)), None);
        assert_eq!(
            said(false, &commit("A <a@example.com>", FINE)),
            Some(SPACE_BEFORE_DATE)
        );
        assert_eq!(said(false, &commit(FINE, "A <a> <b> 7 +0000")), Some(DATE));
        let twice = |name: &str| {
            let headers = format!("tree 1\nauthor {FINE}\ncommitter {FINE}\n{name} {FINE}");
            said(false, &format!("{headers}\n\n"))
        };
        assert_eq!(twice("author"), Some(AUTHORS));
        assert_eq!(twice("committer"), Some(COMMITTERS));
        assert_eq!(twice("tagger"), None);
        assert_eq!(
            said(false, &commit("A\0 <a@example.com> 7 +0000", FINE)),
            Some(NUL)
        );
        assert_eq!(said(false, &format!("{}\0", commit(FINE, FINE))), None);
    }

    #[test]
    fn a_commit_is_held_to_the_lines_git_requires_where_git_looks_for_them() {
        let (author, committer) = (format!("author {FINE}"), format!("committer {FINE}"));
        for (headers, why) in [
            (format!("{author}\n{committer}"), NO_TREE),
            (format!("tree 1\n{committer}"), NO_AUTHOR),
            (format!("tree 1\n{committer}\n{author}"), NO_AUTHOR),
            (
                format!("tree 1\nencoding x\n{author}\n{committer}"),
                NO_AUTHOR,
            ),
            (format!("tree 1\nauthor\n{committer}"), NO_AUTHOR),
            (format!("tree 1\n{author}"), NO_COMMITTER),
            (
                format!("tree 1\n{author}\nencoding x\n{committer}"),
                NO_COMMITTER,
            ),
            (
                format!("tree 1\n{author}\nparent 2\n{committer}"),
                NO_COMMITTER,
            ),
            (format!("tree 1\n{author}\ncommitter A"), NO_EMAIL),
        ] {
            assert_eq!(
                said(false, &format!("{headers}\n\nwritten\n")),
                Some(why),
                "{headers}"
            );
        }
        let ended = format!("tree 1\n{author}\n{committer}");
        assert_eq!(said(false, &format!("{ended}\n")), None);
        assert_eq!(said(false, &format!("{ended}\nencoding x\n\n")), None);
        assert_eq!(said(false, &ended), Some(UNTERMINATED));
        assert_eq!(said(false, ""), Some(UNTERMINATED));
    }

    /// A tag is held to its tagger wherever among its headers the line is,
    /// and need have none.
    #[test]
    fn a_tag_is_held_to_its_lines_and_to_its_tagger_wherever_it_is() {
        let tag = |tagger: &str| format!("object 1\ntype commit\ntag t\n{tagger}\nwritten\n");
        assert_eq!(said(true, &tag("")), None);
        assert_eq!(said(true, &tag(&format!("tagger {FINE}\n"))), None);
        assert_eq!(
            said(true, &tag("tagger A <a@example.com> 07 +0000\n")),
            Some(PADDED)
        );
        assert_eq!(said(true, &tag("author A\n")), None);
        let elsewhere = format!("encoding x\ntagger {FINE}\n");
        assert_eq!(said(true, &tag(&elsewhere)), None);
        assert_eq!(said(true, &tag("encoding x\ntagger A\n")), Some(NO_EMAIL));
        for (headers, why) in [
            ("type commit\ntag t", NO_OBJECT),
            ("type commit\nobject 1\ntag t", NO_OBJECT),
            ("object 1\ntag t", NO_TYPE),
            ("object 1\ntype commit", NO_TAG),
            (
                "object 1\ntype commit\ntagger A <a@example.com> 7 +0000\ntag t",
                NO_TAG,
            ),
        ] {
            assert_eq!(
                said(true, &format!("{headers}\n\nwritten\n")),
                Some(why),
                "{headers}"
            );
        }
        assert_eq!(
            said(true, "object 1\ntype commit\ntag t"),
            Some(UNTERMINATED)
        );
        let twice = format!("tagger {FINE}\ntagger {FINE}\n");
        assert_eq!(said(true, &tag(&twice)), Some(TAGGERS));
        let apart = format!("tagger {FINE}\nencoding x\ntagger {FINE}\n");
        assert_eq!(said(true, &tag(&apart)), Some(TAGGERS));
    }
}
