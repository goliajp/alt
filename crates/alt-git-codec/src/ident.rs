//! Who signed a commit or a tag, as Git reads its `author`, `committer` or
//! `tagger` line: the same line of the object, and the same parts of it.

/// The parts of a line `name <address> seconds zone`, as Git splits it. Bytes
/// are kept as they are: a name is whatever encoding the object says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ident<'a> {
    /// what stands before the first `<`, without the blanks that end it
    pub name: &'a [u8],
    /// what stands between the first `<` and the first `>` after it, blanks and all
    pub email: &'a [u8],
    /// seconds since the epoch, where the line says when as Git reads it:
    /// digits after the last `>`, then a sign and a digit of a zone
    pub seconds: Option<i64>,
}

/// the blanks of Git: it does not ask the locale
fn blank(byte: &u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

impl<'a> Ident<'a> {
    /// The line `name` of the commit or tag `object`, as `git log` finds it:
    /// the last line of the headers that begins with the name and a space.
    /// A line ends at a newline or at a NUL, and the headers at an empty line.
    pub fn line(object: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
        (object.split(|byte| matches!(byte, b'\n' | 0)))
            .take_while(|line| !line.is_empty())
            .filter_map(|line| line.strip_prefix(name)?.strip_prefix(b" "))
            .last()
    }

    /// The parts of `line`, where it has an address in angle brackets.
    pub fn parse(line: &'a [u8]) -> Option<Self> {
        let end = (line.iter().position(|byte| *byte == 0)).unwrap_or(line.len());
        let line = &line[..end];
        let open = line.iter().position(|byte| *byte == b'<')?;
        let close = open + 1 + line[open + 1..].iter().position(|byte| *byte == b'>')?;
        let name = &line[..open];
        let name = &name[..name
            .iter()
            .rposition(|byte| !blank(byte))
            .map_or(0, |at| at + 1)];
        // a line with a `>` more is read for when after the last of them
        let last = line.iter().rposition(|byte| *byte == b'>')?;
        Some(Self {
            name,
            email: &line[open + 1..close],
            seconds: when(&line[last + 1..]),
        })
    }
}

/// the seconds of what follows the address, where a zone follows them
fn when(rest: &[u8]) -> Option<i64> {
    let unblank = |text: &[u8]| text.iter().position(|byte| !blank(byte));
    let rest = &rest[unblank(rest)?..];
    let digits = (rest.iter().position(|byte| !byte.is_ascii_digit())).unwrap_or(rest.len());
    let zone = &rest[digits..];
    let zone = &zone[unblank(zone)?..];
    if digits == 0 || !matches!(zone, [b'+' | b'-', digit, ..] if digit.is_ascii_digit()) {
        return None;
    }
    // seconds Git cannot hold are shown as the epoch
    let seconds = (rest[..digits].iter()).try_fold(0i64, |seconds, digit| {
        seconds
            .checked_mul(10)?
            .checked_add(i64::from(digit - b'0'))
    });
    Some(seconds.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Parts = Option<(String, String, Option<i64>)>;

    fn parsed(line: &[u8]) -> Parts {
        Ident::parse(line).map(|ident| {
            let text = |bytes| String::from_utf8_lossy(bytes).into_owned();
            (text(ident.name), text(ident.email), ident.seconds)
        })
    }

    fn of(name: &str, email: &str, seconds: Option<i64>) -> Parts {
        Some((name.to_owned(), email.to_owned(), seconds))
    }

    #[test]
    fn an_ident_line_is_split_at_the_first_brackets_and_read_for_when_after_the_last() {
        let a = "a@example.com";
        let cases: [(&[u8], Parts); 22] = [
            (
                b"A U Thor <a@example.com> 1700000000 +0900",
                of("A U Thor", a, Some(1_700_000_000)),
            ),
            (
                b"A <first@example.com> <a@example.com> 7 +0000",
                of("A", "first@example.com", Some(7)),
            ),
            (
                b"A <B <a@example.com> 7 +0000",
                of("A", "B <a@example.com", Some(7)),
            ),
            (b"A >B <a@example.com> 7 +0000", of("A >B", a, Some(7))),
            (b"A <a>b@example.com> 7 +0000", of("A", "a", Some(7))),
            (
                b"A <a@example.com> 7 +0000 <b@example.com> 5 +0100",
                of("A", a, Some(5)),
            ),
            (b"A <a@example.com> 7 +0000 >", of("A", a, None)),
            (b"A <a@example.com>", of("A", a, None)),
            (b"A <a@example.com> soon +0000", of("A", a, None)),
            (b"A <a@example.com> 17x +0000", of("A", a, None)),
            (b"A <a@example.com> 7", of("A", a, None)),
            (b"A <a@example.com> 7 0000", of("A", a, None)),
            (b"A <a@example.com> -5 +0000", of("A", a, None)),
            (b"A <a@example.com> 7 +9", of("A", a, Some(7))),
            (b"A <a@example.com>\r7\t-0a00", of("A", a, Some(7))),
            (b"A <a@example.com> \x0b7 +0000", of("A", a, None)),
            (b"A <a@example.com> 0123 +0000", of("A", a, Some(123))),
            (
                b"A <a@example.com> 9223372036854775807 +0000",
                of("A", a, Some(i64::MAX)),
            ),
            (
                b"A <a@example.com> 9223372036854775808 +0000",
                of("A", a, Some(0)),
            ),
            (b" A \t <a@example.com> 7 +0000", of(" A", a, Some(7))),
            (
                b"A < a@example.com > 7 +0000",
                of("A", " a@example.com ", Some(7)),
            ),
            (
                b"A <a@example.com>\0 <b@example.com> 7 +0000",
                of("A", a, None),
            ),
        ];
        for (line, parts) in cases {
            assert_eq!(parsed(line), parts, "{}", String::from_utf8_lossy(line));
        }
        assert_eq!(parsed(b"<> 7 +0000"), of("", "", Some(7)));
        for none in [
            &b""[..],
            b"A U Thor 7 +0000",
            b"A a@example.com> 7 +0000",
            b"A <a@example.com 7 +0000",
            b"A\0B <a@example.com> 7 +0000",
            b"A <a\0b@example.com> 7 +0000",
        ] {
            assert_eq!(parsed(none), None, "{}", String::from_utf8_lossy(none));
        }
    }

    #[test]
    fn the_line_of_an_object_is_the_last_of_its_headers_with_the_name() {
        let object = b"tree 1\nauthor A <a@example.com> 1 +0000\n second\nodd\n\
            committer C <c@example.com> 2 +0000\nauthor B\n\nauthor in the message\n";
        let line = |object, name: &str| {
            let line = Ident::line(object, name.as_bytes());
            line.map(|line| String::from_utf8_lossy(line).into_owned())
        };
        assert_eq!(line(&object[..], "author").as_deref(), Some("B"));
        let committer = Some("C <c@example.com> 2 +0000");
        assert_eq!(line(&object[..], "committer").as_deref(), committer);
        assert_eq!(line(&object[..], "tagger"), None);
        assert_eq!(line(&object[..], "auth"), None);
        // a message is no header; a NUL ends its line, and the headers where it begins one
        assert_eq!(line(b"tree 1\n\nauthor A\n", "author"), None);
        let cut = b"tree 1\nauthor A <a\0b> 1 +0000\ncommitter C <c@example.com> 2 +0000\n\n";
        assert_eq!(line(&cut[..], "author").as_deref(), Some("A <a"));
        assert_eq!(line(&cut[..], "committer").as_deref(), committer);
        assert_eq!(
            line(b"tree 1\nauthor A\0\ncommitter C\n", "committer"),
            None
        );
        assert_eq!(line(b"committer C", "committer").as_deref(), Some("C"));
        assert_eq!(line(b"committer", "committer"), None);
        assert_eq!(line(b"", "author"), None);
    }
}
