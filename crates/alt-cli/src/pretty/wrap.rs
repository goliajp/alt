//! `%w(width,indent1,indent2)`: what follows it wrapped at so many
//! columns, the first line indented by one count and the rest by another.

use super::pad::{escape_len, first_width, is_space};

/// How the text from `start` on is wrapped.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Wrap {
    pub(super) width: usize,
    pub(super) indent1: usize,
    pub(super) indent2: usize,
}

/// Where the text not yet wrapped starts, and how it is to be wrapped.
#[derive(Default)]
pub(super) struct Wrapping {
    start: usize,
    set: Wrap,
}

impl Wrapping {
    /// Wraps what `out` has got since the last time as was set then, and
    /// sets `next` for what comes.
    pub(super) fn rewrap(&mut self, out: &mut Vec<u8>, next: Wrap) {
        if self.set == next {
            return;
        }
        if self.start < out.len() {
            let tail = out.split_off(self.start);
            wrapped(out, &tail, self.set);
        }
        self.start = out.len();
        self.set = next;
    }
}

/// Each line of `text` indented, the first by one count and the rest by
/// the other.
fn indented(out: &mut Vec<u8>, text: &[u8], set: Wrap) {
    let mut indent = set.indent1;
    for line in text.split_inclusive(|b| *b == b'\n') {
        out.extend(std::iter::repeat_n(b' ', indent));
        out.extend_from_slice(line);
        indent = set.indent2;
    }
}

/// Adds `text` to `out` wrapped as `set` says, word by word as git wraps
/// it: a line break in it stays one before what is no letter or digit.
fn wrapped(out: &mut Vec<u8>, text: &[u8], set: Wrap) {
    if set.width == 0 {
        return indented(out, text, set);
    }
    let from = out.len();
    if !wrapped_as(out, text, set, true) {
        // not UTF-8: every byte is a column
        out.truncate(from);
        wrapped_as(out, text, set, false);
    }
}

/// [`wrapped`] with the columns counted by character where `utf8`;
/// `false` where a character is found that is none.
fn wrapped_as(out: &mut Vec<u8>, text: &[u8], set: Wrap, utf8: bool) -> bool {
    let byte = |at: usize| text.get(at).copied().unwrap_or(0);
    let (mut at, mut bol) = (0, 0);
    let (mut w, mut indent) = (set.indent1 as i64, set.indent1);
    let mut space: Option<usize> = None;
    loop {
        at += escape_len(&text[at.min(text.len())..]);
        let c = byte(at);
        if c != 0 && !is_space(c) {
            match (utf8, first_width(&text[at..])) {
                (false, _) => (w, at) = (w + 1, at + 1),
                (true, Some((columns, len))) => (w, at) = (w + i64::from(columns), at + len),
                (true, None) => return false,
            }
            continue;
        }
        let mut broken = None;
        if w <= set.width as i64 || space.is_none() {
            if c == 0 && at == bol {
                return true;
            }
            match space {
                Some(space) => out.extend_from_slice(&text[space..at]),
                None => {
                    out.extend(std::iter::repeat_n(b' ', indent));
                    out.extend_from_slice(&text[bol..at]);
                }
            }
            if c == 0 {
                return true;
            }
            space = Some(at);
            if c == b'\t' {
                w |= 0x07;
            } else if c == b'\n' {
                let next = byte(at + 1);
                space = Some(at + 1);
                if next == b'\n' {
                    out.push(b'\n');
                    broken = space;
                } else if !next.is_ascii_alphanumeric() {
                    broken = space;
                } else {
                    out.push(b' ');
                }
            }
            if broken.is_none() {
                w += 1;
                at += 1;
                continue;
            }
        }
        // a new line, from after the white space it is broken at
        let at_space = broken.or(space).unwrap_or(at);
        out.push(b'\n');
        let skip = usize::from(is_space(byte(at_space)));
        at = at_space + skip;
        bol = at;
        space = None;
        (w, indent) = (set.indent2 as i64, set.indent2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(text: &str, width: usize, indent1: usize, indent2: usize) -> String {
        let mut out = Vec::new();
        let set = Wrap {
            width,
            indent1,
            indent2,
        };
        wrapped(&mut out, text.as_bytes(), set);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn words_go_to_the_next_line_at_the_width() {
        assert_eq!(wrap("one two three four", 9, 0, 0), "one two\nthree\nfour");
        assert_eq!(wrap("one two three", 9, 2, 4), "  one two\n    three");
        // without a width the lines are only indented
        assert_eq!(wrap("one\ntwo\n", 0, 1, 2), " one\n  two\n");
        // a word wider than the width stays whole
        assert_eq!(wrap("abcdefghij k", 4, 0, 0), "abcdefghij\nk");
    }
}
