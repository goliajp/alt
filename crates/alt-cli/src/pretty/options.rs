//! The options some placeholders take in parentheses, read as git
//! reads them.

use alt_bytes::ByteSlice;

use super::wrap::Wrap;
use super::{args, decorate, describe, trailers};

/// Reads the options of `%(trailers...)` from after its name on: how
/// they lay the trailers out and the bytes read, the `)` among them.
pub(super) fn trailers(after: &[u8]) -> Option<(trailers::Options, usize)> {
    let mut rest = after;
    let mut options = trailers::Options::default();
    if let Some(given) = rest.strip_prefix(b":") {
        rest = given;
        while rest.first() != Some(&b')') {
            let on = |name: &[u8]| args::switch(rest, name);
            if let Some((key, after)) = args::value(rest, b"key") {
                let key = key?;
                options
                    .keys
                    .push(key.strip_suffix(b":").unwrap_or(key).to_vec());
                (options.only, rest) = (true, after);
            } else if let Some((value, after)) = args::value(rest, b"separator") {
                options.separator = Some(args::literal(value.unwrap_or_default()));
                rest = after;
            } else if let Some((value, after)) = args::value(rest, b"key_value_separator") {
                options.key_value_separator = Some(args::literal(value.unwrap_or_default()));
                rest = after;
            } else if let Some((on, after)) = on(b"only") {
                (options.only, rest) = (on, after);
            } else if let Some((on, after)) = on(b"unfold") {
                (options.unfold, rest) = (on, after);
            } else if let Some((on, after)) = on(b"keyonly") {
                (options.key_only, rest) = (on, after);
            } else if let Some((on, after)) = on(b"valueonly") {
                (options.value_only, rest) = (on, after);
            } else {
                break;
            }
        }
    }
    (rest.first() == Some(&b')')).then(|| (options, after.len() - rest.len() + 1))
}

/// Reads `w([width[,indent1[,indent2]]])`: how to wrap, and the bytes read.
pub(super) fn wrap_of(placeholder: &[u8]) -> Option<(Wrap, usize)> {
    use super::pad::{LIMIT, leading_number};
    let end = placeholder.find_byte(b')')?;
    let mut numbers = [0i64; 3];
    let mut rest = &placeholder[2..end];
    if !rest.is_empty() {
        for (at, number) in numbers.iter_mut().enumerate() {
            let (read, taken) = leading_number(rest).unwrap_or((0, 0));
            (*number, rest) = (read, &rest[taken..]);
            match rest.strip_prefix(b",") {
                Some(after) if at < 2 => rest = after,
                _ => break,
            }
        }
        if !rest.is_empty() {
            return None;
        }
    }
    if numbers.iter().any(|number| !(0..=LIMIT).contains(number)) {
        return None;
    }
    let [width, indent1, indent2] = numbers.map(|number| number as usize);
    let wrap = Wrap {
        width,
        indent1,
        indent2,
    };
    Some((wrap, end + 1))
}

/// Reads the options of `%(decorate...)` from after its name on: the
/// words they set and the bytes read, the `)` among them.
pub(super) fn decorations(after: &[u8]) -> Option<(decorate::Words, usize)> {
    let mut words = decorate::Words::default();
    let mut rest = after;
    if let Some(options) = rest.strip_prefix(b":") {
        rest = options;
        loop {
            let names: [(&[u8], &mut Option<Vec<u8>>); 5] = [
                (b"prefix", &mut words.prefix),
                (b"suffix", &mut words.suffix),
                (b"separator", &mut words.separator),
                (b"pointer", &mut words.pointer),
                (b"tag", &mut words.tag),
            ];
            let mut read = false;
            for (name, word) in names {
                if let Some((value, after)) = args::value(rest, name) {
                    let value = args::literal(value.unwrap_or_default());
                    (*word, rest, read) = (Some(value), after, true);
                    break;
                }
            }
            if !read {
                break;
            }
        }
    }
    (rest.first() == Some(&b')')).then(|| (words, after.len() - rest.len() + 1))
}

/// Reads the options of `%(describe...)` from after its name on: what
/// they ask of the description and the bytes read, the `)` among them.
pub(super) fn describe(after: &[u8]) -> Option<(describe::Options, usize)> {
    let mut options = describe::Options::default();
    let mut rest = after;
    if let Some(given) = rest.strip_prefix(b":") {
        rest = given;
        loop {
            if let Some((on, after)) = args::switch(rest, b"tags") {
                (options.tags, rest) = (on, after);
            } else if let Some((value, after)) = args::value(rest, b"abbrev") {
                let digits = std::str::from_utf8(value.filter(|v| !v.is_empty())?).ok()?;
                let digits: i64 = digits.parse().ok()?;
                // a number below zero is the least there is
                let digits = if digits < 0 { 1 } else { digits.min(64) };
                (options.abbrev, rest) = (Some(digits as usize), after);
            } else if let Some((Some(_), after)) = args::value(rest, b"tags") {
                // as in git, a value that is no yes or no is passed over,
                // and nothing after it is read
                rest = after;
                break;
            } else if let Some((value, after)) = args::value(rest, b"exclude") {
                options
                    .excludes
                    .push(value.filter(|v| !v.is_empty())?.to_vec());
                rest = after;
            } else if let Some((value, after)) = args::value(rest, b"match") {
                options
                    .matches
                    .push(value.filter(|v| !v.is_empty())?.to_vec());
                rest = after;
            } else {
                break;
            }
        }
    }
    (rest.first() == Some(&b')')).then(|| (options, after.len() - rest.len() + 1))
}
