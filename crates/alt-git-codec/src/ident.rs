//! Who signed a commit or a tag, as its `author`, `committer` or `tagger` line has it.

/// The parts of a line `name <address> seconds zone`. Bytes are kept as they
/// are: a name is whatever encoding the object says, and an address is no
/// more than what stands between the last pair of angle brackets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ident<'a> {
    pub name: &'a [u8],
    pub email: &'a [u8],
    /// seconds since the epoch, where the line has them
    pub seconds: Option<i64>,
}

impl<'a> Ident<'a> {
    /// The parts of `line`, where it has an address in angle brackets.
    pub fn parse(line: &'a [u8]) -> Option<Self> {
        let close = line.iter().rposition(|byte| *byte == b'>')?;
        let open = line[..close].iter().rposition(|byte| *byte == b'<')?;
        let seconds = (line[close + 1..].split(|byte| *byte == b' '))
            .find(|token| !token.is_empty())
            .and_then(|token| core::str::from_utf8(token).ok()?.parse().ok());
        Some(Self {
            name: line[..open].trim_ascii(),
            email: line[open + 1..close].trim_ascii(),
            seconds,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ident_line_is_a_name_an_address_in_brackets_and_when() {
        let parsed = |line: &'static str| {
            Ident::parse(line.as_bytes()).map(|ident| {
                let text = |bytes| String::from_utf8_lossy(bytes).into_owned();
                (text(ident.name), text(ident.email), ident.seconds)
            })
        };
        let of =
            |name: &str, email: &str, seconds| Some((name.to_owned(), email.to_owned(), seconds));
        assert_eq!(
            parsed("A U Thor <a@example.com> 1700000000 +0900"),
            of("A U Thor", "a@example.com", Some(1_700_000_000))
        );
        assert_eq!(
            parsed("<a@example.com> -5 +0000"),
            of("", "a@example.com", Some(-5))
        );
        // the last pair of brackets holds the address; a name may have brackets of its own
        assert_eq!(
            parsed("A <B> <a@example.com> 1 +0000"),
            of("A <B>", "a@example.com", Some(1))
        );
        assert_eq!(
            parsed("A < a@example.com >"),
            of("A", "a@example.com", None)
        );
        assert_eq!(
            parsed("A <a@example.com> soon"),
            of("A", "a@example.com", None)
        );
        assert_eq!(parsed("A <>  7 +0000"), of("A", "", Some(7)));
        for none in [
            "",
            "A U Thor",
            "A a@example.com> 1 +0000",
            "A <a@example.com 1 +0000",
        ] {
            assert_eq!(parsed(none), None, "{none}");
        }
    }
}
