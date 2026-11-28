//! `%<(N)`, `%>(N)`, `%><(N)` and `%>>(N)`: the next placeholder laid
//! out in so many columns, and what is cut from one that is wider.

use super::width_table::{DOUBLE, ZERO};

/// The most columns a format may pad or wrap to, as for git.
pub(super) const LIMIT: i64 = 16 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Flush {
    /// the text at the left, `%<`
    Right,
    /// the text at the right, `%>`
    Left,
    /// the text at the right, into the spaces before it where it is
    /// too wide, `%>>`
    LeftAndSteal,
    /// the text in the middle, `%><`
    Both,
}

#[derive(Clone, Copy, PartialEq)]
enum Cut {
    Nothing,
    Left,
    Middle,
    Right,
}

/// How the next placeholder is laid out.
#[derive(Clone, Copy)]
pub(super) struct Pad {
    /// the columns it takes, or below zero the column it ends at
    width: i64,
    pub(super) flush: Flush,
    cut: Cut,
}

fn within(ranges: &[(u32, u32)], c: u32) -> bool {
    let at = ranges.partition_point(|(_, last)| *last < c);
    ranges.get(at).is_some_and(|(first, _)| *first <= c)
}

/// The columns `c` takes, as git counts them: a control character takes
/// one back.
fn columns(c: char) -> i32 {
    let c = c as u32;
    match c {
        _ if c < 32 || (0x7f..0xa0).contains(&c) => -1,
        _ if within(&ZERO, c) => 0,
        _ if within(&DOUBLE, c) => 2,
        _ => 1,
    }
}

/// The white space git knows.
pub(super) fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

/// How much of `text` is left without the bytes at its end that `gone`
/// takes.
pub(super) fn kept_len(text: &[u8], gone: impl Fn(u8) -> bool) -> usize {
    text.iter().rposition(|b| !gone(*b)).map_or(0, |at| at + 1)
}

/// `text` without the white space at its ends.
pub(super) fn trimmed(text: &[u8]) -> &[u8] {
    let text = &text[..kept_len(text, is_space)];
    let lead = text.iter().take_while(|b| is_space(**b)).count();
    &text[lead..]
}

/// The number `text` starts with, as C's `strtol` reads one: after any
/// white space, with a sign or without, and whatever follows it. With it
/// the bytes read; `None` where there is no digit.
pub(super) fn leading_number(text: &[u8]) -> Option<(i64, usize)> {
    let space = text.iter().take_while(|b| is_space(**b)).count();
    let signed = matches!(text.get(space), Some(b'-' | b'+'));
    let from = space + usize::from(signed);
    let digits = text[from..].iter().take_while(|b| b.is_ascii_digit());
    let digits = digits.count();
    if digits == 0 {
        return None;
    }
    let number = std::str::from_utf8(&text[space..from + digits]).ok()?;
    // more than fits is more than any limit
    let number = number.parse::<i64>().unwrap_or(i64::MAX);
    Some((number, from + digits))
}

/// How long the escape sequence that sets the display mode at the start
/// of `text` is; none where it starts with no such sequence.
pub(super) fn escape_len(text: &[u8]) -> usize {
    let Some(rest) = text.strip_prefix(b"\x1b[") else {
        return 0;
    };
    let digits = rest
        .iter()
        .take_while(|b| b.is_ascii_digit() || **b == b';');
    let digits = digits.count();
    match rest.get(digits) {
        Some(b'm') => digits + 3,
        _ => 0,
    }
}

/// The characters of `text`, each with its bytes and its columns; an
/// escape sequence is one of no column. `None` where `text` is not UTF-8.
fn glyphs(text: &[u8]) -> Option<Vec<(&[u8], usize)>> {
    let mut found = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let skip = escape_len(rest);
        if skip > 0 {
            found.push((&rest[..skip], 0));
            rest = &rest[skip..];
            continue;
        }
        let len = match rest[0] {
            0..0x80 => 1,
            0xc0..0xe0 => 2,
            0xe0..0xf0 => 3,
            0xf0..0xf8 => 4,
            _ => return None,
        };
        let c = std::str::from_utf8(rest.get(..len)?).ok()?.chars().next()?;
        found.push((&rest[..len], columns(c).max(0) as usize));
        rest = &rest[len..];
    }
    Some(found)
}

/// The columns `text` takes, its bytes where it is not UTF-8.
pub(super) fn width(text: &[u8]) -> usize {
    match glyphs(text) {
        Some(glyphs) => glyphs.iter().map(|glyph| glyph.1).sum(),
        None => text.len(),
    }
}

/// The columns of the character `text` starts with and the bytes it is
/// of; `None` where it starts with none.
pub(super) fn first_width(text: &[u8]) -> Option<(i32, usize)> {
    let len = match *text.first()? {
        0..0x80 => 1,
        0xc0..0xe0 => 2,
        0xe0..0xf0 => 3,
        0xf0..0xf8 => 4,
        _ => return None,
    };
    let c = std::str::from_utf8(text.get(..len)?).ok()?.chars().next()?;
    Some((columns(c), len))
}

/// `text` with `put` in place of the `cut` columns from column `from`
/// on; the escape sequences among them stay.
fn replaced(text: &[u8], from: usize, cut: usize, put: &[u8]) -> Vec<u8> {
    let Some(glyphs) = glyphs(text) else {
        return text.to_vec();
    };
    let (mut out, mut at, mut put) = (Vec::new(), 0, Some(put));
    for (bytes, columns) in glyphs {
        let old = at;
        at += columns;
        // what takes no column is never cut
        if columns > 0 && from <= old && old < from + cut {
            out.extend_from_slice(put.take().unwrap_or_default());
            continue;
        }
        out.extend_from_slice(bytes);
    }
    out
}

impl Pad {
    /// Reads `<(N[,trunc|ltrunc|mtrunc])` and its like at the start of
    /// `placeholder`: the layout and the bytes read, or `None` where it
    /// is none, which stays as it is written.
    pub(super) fn parse(placeholder: &[u8]) -> Option<(Pad, usize)> {
        let (flush, mut at) = match placeholder {
            [b'<', ..] => (Flush::Right, 1),
            [b'>', b'<', ..] => (Flush::Both, 2),
            [b'>', b'>', ..] => (Flush::LeftAndSteal, 2),
            [b'>', ..] => (Flush::Left, 1),
            _ => return None,
        };
        let to_column = placeholder.get(at) == Some(&b'|');
        at += usize::from(to_column);
        if placeholder.get(at) != Some(&b'(') {
            return None;
        }
        let start = at + 1;
        let rest = &placeholder[start..];
        let Some(end) = rest.iter().position(|b| matches!(b, b',' | b')')) else {
            return None;
        };
        let Some((width, _)) = leading_number(&rest[..end]) else {
            return None;
        };
        // a width counted from the right edge needs a terminal, which
        // git takes to be 80 columns wide where there is none
        let width = match width {
            0 => return None,
            _ if !(-LIMIT..=LIMIT).contains(&width) => return None,
            _ if width < 0 && to_column && width + 80 >= 0 => width + 80,
            _ if width < 0 => return None,
            _ => width,
        };
        let (cut, len) = match rest[end] {
            b',' => {
                let after = &rest[end + 1..];
                let Some(close) = after.iter().position(|b| *b == b')') else {
                    return None;
                };
                let cut = match &after[..close] {
                    b"trunc" => Cut::Right,
                    b"ltrunc" => Cut::Left,
                    b"mtrunc" => Cut::Middle,
                    _ => return None,
                };
                (cut, start + end + 1 + close + 1)
            }
            _ => (Cut::Nothing, start + end + 1),
        };
        let width = if to_column { -width } else { width };
        Some((Pad { width, flush, cut }, len))
    }

    /// Adds `text`, what the placeholder came to, to `out` in the
    /// columns set for it.
    pub(super) fn lay(self, out: &mut Vec<u8>, mut text: Vec<u8>) {
        let mut padding = self.width;
        if padding < 0 {
            // the columns the line has so far, its newline none of them
            let line = out.iter().rposition(|b| *b == b'\n').unwrap_or(0);
            padding = -padding - width(&out[line..]) as i64;
        }
        let len = width(&text) as i64;
        let mut flush = self.flush;
        if flush == Flush::LeftAndSteal {
            self.steal(out, &mut text, len, &mut padding);
            flush = Flush::Left;
        }
        if len > padding {
            let cut = (len - (padding - 2)).max(0) as usize;
            let from = match self.cut {
                Cut::Nothing => return out.extend_from_slice(&text),
                Cut::Left => 0,
                Cut::Middle => padding / 2 - 1,
                Cut::Right => padding - 2,
            };
            return out.extend_from_slice(&replaced(&text, from.max(0) as usize, cut, b".."));
        }
        let spaces = (padding - len) as usize;
        let before = match flush {
            Flush::Left => spaces,
            Flush::Both => spaces / 2,
            _ => 0,
        };
        out.extend(std::iter::repeat_n(b' ', before));
        out.extend_from_slice(&text);
        out.extend(std::iter::repeat_n(b' ', spaces - before));
    }

    /// Takes for a text of `len` columns the spaces `out` ends with, as
    /// many as it is too wide by; the escape sequences among them go
    /// before the text.
    fn steal(self, out: &mut Vec<u8>, text: &mut Vec<u8>, len: i64, padding: &mut i64) {
        let mut end = out.len();
        while len > *padding && end > 1 {
            if out[end - 1] == b' ' {
                end -= 1;
                *padding += 1;
                continue;
            }
            if out[end - 1] != b'm' {
                break;
            }
            let from = end.saturating_sub(10).max(1);
            let Some(escape) = out[from..end].iter().rposition(|b| *b == 0x1b) else {
                break;
            };
            let escape = from + escape;
            if escape_len(&out[escape..end]) != end - escape {
                break;
            }
            text.splice(0..0, out[escape..end].iter().copied());
            end = escape;
        }
        out.truncate(end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_takes_the_columns_a_terminal_gives_it() {
        assert_eq!(width(b"abc"), 3);
        assert_eq!(width("日本語".as_bytes()), 6);
        assert_eq!(width("e\u{301}".as_bytes()), 1);
        assert_eq!(width(b"\x1b[1;31mred\x1b[m"), 3);
        assert_eq!(width(b"a\tb\n"), 2);
        // what is not UTF-8 is counted in bytes
        assert_eq!(width(b"\xff\xfe"), 2);
    }

    #[test]
    fn columns_are_cut_out_and_escapes_stay() {
        assert_eq!(replaced(b"abcdef", 3, 3, b".."), b"abc..");
        assert_eq!(replaced(b"abcdef", 0, 3, b".."), b"..def");
        assert_eq!(replaced(b"a\x1b[mbcdef", 1, 2, b".."), b"a\x1b[m..def");
    }
}
