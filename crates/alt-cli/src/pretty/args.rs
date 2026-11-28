//! The options of a placeholder in parentheses: `name` or `name=value`,
//! set apart by commas, up to the `)`.

/// Reads the option `name` at the start of `rest`: its value, where it
/// has one, and what follows it, a `)` or the next option.
pub(super) fn value<'a>(rest: &'a [u8], name: &[u8]) -> Option<(Option<&'a [u8]>, &'a [u8])> {
    let after = rest.strip_prefix(name)?;
    let (value, after) = match after.strip_prefix(b"=") {
        Some(value) => {
            let end = value.iter().position(|b| matches!(b, b',' | b')'));
            let end = end.unwrap_or(value.len());
            (Some(&value[..end]), &value[end..])
        }
        None => (None, after),
    };
    match after {
        [b',', after @ ..] => Some((value, after)),
        [b')', ..] => Some((value, after)),
        _ => None,
    }
}

/// Reads the option `name` at the start of `rest` as one that is on or
/// off: on where it has no value.
pub(super) fn switch<'a>(rest: &'a [u8], name: &[u8]) -> Option<(bool, &'a [u8])> {
    let (value, after) = value(rest, name)?;
    let on = match value {
        None => true,
        Some(b"") => false,
        Some(word) => {
            let word = word.to_ascii_lowercase();
            match &word[..] {
                b"true" | b"yes" | b"on" => true,
                b"false" | b"no" | b"off" => false,
                digits => std::str::from_utf8(digits).ok()?.parse::<i64>().ok()? != 0,
            }
        }
    };
    Some((on, after))
}

/// `text` with `%n`, `%xNN` and `%%` filled in.
pub(super) fn literal(text: &[u8]) -> Vec<u8> {
    let hex = |digit: u8| (digit as char).to_digit(16).map(|value| value as u8);
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.iter().position(|b| *b == b'%') {
        out.extend_from_slice(&rest[..at]);
        rest = &rest[at + 1..];
        let taken = match rest {
            [b'%', ..] => (1, out.push(b'%')).0,
            [b'n', ..] => (1, out.push(b'\n')).0,
            [b'x', high, low, ..] => match hex(*high).zip(hex(*low)) {
                Some((high, low)) => (3, out.push(high << 4 | low)).0,
                None => (0, out.push(b'%')).0,
            },
            _ => (0, out.push(b'%')).0,
        };
        rest = &rest[taken..];
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_is_read_up_to_the_next_or_the_end() {
        assert_eq!(
            value(b"key=a,only)", b"key"),
            Some((Some(&b"a"[..]), &b"only)"[..]))
        );
        assert_eq!(value(b"only)", b"only"), Some((None, &b")"[..])));
        assert_eq!(value(b"onlyx)", b"only"), None);
        assert_eq!(switch(b"unfold=no)", b"unfold"), Some((false, &b")"[..])));
        assert_eq!(switch(b"unfold=maybe)", b"unfold"), None);
        assert_eq!(literal(b"a%x2Cb%n%%%z"), b"a,b\n%%z");
    }
}
