//! The placeholders of a format, each filled in from one commit.

use alt_bytes::ByteSlice;

use super::message::{from_subject, sanitized, subject};
use super::pad::Pad;
use super::wrap::Wrapping;
use super::{Ident, Shown, Source, color, decorate, options, trailers};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// What filling a format in carries from one placeholder to the next.
#[derive(Default)]
pub(super) struct State {
    /// how the next placeholder is laid out
    pad: Option<Pad>,
    pub(super) wrapping: Wrapping,
}

/// A commit with its headers and its message told apart.
pub(super) struct Parsed<'a> {
    shown: &'a Shown<'a>,
    headers: &'a [u8],
    message: &'a [u8],
}

fn hex(digit: u8) -> Option<u8> {
    (digit as char).to_digit(16).map(|value| value as u8)
}

impl<'a> Parsed<'a> {
    pub(super) fn of(shown: &'a Shown<'a>) -> Self {
        let (headers, message) = match shown.payload.find(b"\n\n") {
            Some(at) => (&shown.payload[..at], &shown.payload[at + 2..]),
            None => (shown.payload, &[][..]),
        };
        Parsed {
            shown,
            headers,
            message,
        }
    }

    fn header(&self, name: &[u8]) -> &'a [u8] {
        let mut lines = self.headers.lines();
        let found = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(b" "));
        found.unwrap_or_default()
    }

    fn parents(&self) -> impl Iterator<Item = &'a [u8]> {
        let lines = self.headers.lines();
        lines.filter_map(|line| line.strip_prefix(b"parent "))
    }

    /// Fills in the placeholder `placeholder` starts with, after its
    /// `%`, with what a `+`, a `-` or a space before it asks for: a
    /// newline or a space before what it comes to, or the newlines before
    /// it gone where it comes to nothing. The bytes read; none where it is
    /// no placeholder, which stays as it is written.
    pub(super) fn item(
        &self,
        out: &mut Vec<u8>,
        placeholder: &[u8],
        state: &mut State,
    ) -> Res<usize> {
        let magic = placeholder
            .first()
            .filter(|c| matches!(c, b'-' | b'+' | b' '));
        let rest = &placeholder[usize::from(magic.is_some())..];
        if magic.is_some() && rest.first() == Some(&b'w') {
            return Ok(0);
        }
        let from = out.len();
        let taken = match state.pad.take() {
            None => self.one(out, rest, state)?,
            Some(pad) => {
                let taken = self.padded(out, rest, state, pad)?;
                state.pad = None;
                taken
            }
        };
        let Some(magic) = magic else {
            return Ok(taken);
        };
        match (magic, out.len() == from) {
            (b'-', true) => out.truncate(super::pad::kept_len(out, |c| c == b'\n')),
            (b'+', false) => out.insert(from, b'\n'),
            (b' ', false) => out.insert(from, b' '),
            _ => {}
        }
        Ok(taken + 1)
    }

    /// The placeholder, and the colours before it, in the columns `pad`
    /// sets.
    fn padded(
        &self,
        out: &mut Vec<u8>,
        placeholder: &[u8],
        state: &mut State,
        pad: Pad,
    ) -> Res<usize> {
        let (mut local, mut total, mut rest) = (Vec::new(), 0, placeholder);
        loop {
            let colour = rest.first() == Some(&b'C');
            let taken = self.one(&mut local, rest, state)?;
            total += taken;
            rest = &rest[taken..];
            if !colour || rest.first() != Some(&b'%') {
                break;
            }
            rest = &rest[1..];
            total += 1;
        }
        pad.lay(out, local);
        Ok(total)
    }

    /// One placeholder, with nothing before its letter.
    fn one(&self, out: &mut Vec<u8>, placeholder: &[u8], state: &mut State) -> Res<usize> {
        Ok(match placeholder {
            [b'n', ..] => (1, out.push(b'\n')).0,
            [b'x', high, low, ..] => match hex(*high).zip(hex(*low)) {
                Some((high, low)) => (3, out.push(high << 4 | low)).0,
                None => 0,
            },
            [b'C', ..] => color::placed(out, placeholder)?,
            [b'w', b'(', ..] => match options::wrap_of(placeholder) {
                Some((wrap, taken)) => (taken, state.wrapping.rewrap(out, wrap)).0,
                None => 0,
            },
            [b'<' | b'>', ..] => match Pad::parse(placeholder) {
                Some((pad, taken)) => (taken, state.pad = Some(pad)).0,
                None => 0,
            },
            [b'x' | b'w', ..] => 0,
            _ => self.of_commit(out, placeholder)?,
        })
    }

    /// A placeholder that is filled in from the commit.
    fn of_commit(&self, out: &mut Vec<u8>, placeholder: &[u8]) -> Res<usize> {
        let (shown, around) = (self.shown, self.shown.around);
        let mut add = |bytes: &[u8]| out.extend_from_slice(bytes);
        Ok(match placeholder {
            [b'H', ..] => (1, add(shown.oid.to_string().as_bytes())).0,
            [b'h', ..] => (1, add(around.short(&shown.oid.to_string())?.as_bytes())).0,
            [b'T', ..] => (1, add(self.header(b"tree"))).0,
            [b't', ..] => {
                let tree = self.header(b"tree").to_str_lossy();
                (1, add(around.short(&tree)?.as_bytes())).0
            }
            [b'P', ..] => (1, add(&self.parents().collect::<Vec<_>>().join(&b' '))).0,
            [b'p', ..] => {
                let mut short = Vec::new();
                for parent in self.parents() {
                    short.push(around.short(&parent.to_str_lossy())?);
                }
                (1, add(short.join(" ").as_bytes())).0
            }
            // no log of alt marks a side or a boundary
            [b'm', ..] => (1, add(b">")).0,
            [who @ (b'a' | b'c'), part, ..] => {
                let name: &[u8] = if *who == b'a' {
                    b"author"
                } else {
                    b"committer"
                };
                match Ident::of(self.header(name)).write(out, *part, &around.clock) {
                    true => 2,
                    false => 0,
                }
            }
            [b'e', ..] => (1, add(shown.encoding.unwrap_or_default())).0,
            [b'B', ..] => (1, add(self.message)).0,
            [b's', ..] => (1, add(&subject(self.message).0)).0,
            [b'b', ..] => (1, add(subject(self.message).1)).0,
            [b'f', ..] => {
                let first = from_subject(self.message).lines().next();
                (1, add(&sanitized(first.unwrap_or_default()))).0
            }
            _ => self.of_what_is_around(out, placeholder)?,
        })
    }

    /// A placeholder that is filled in from what else the repository
    /// holds of the commit, or that no log of alt has anything for.
    fn of_what_is_around(&self, out: &mut Vec<u8>, placeholder: &[u8]) -> Res<usize> {
        let (shown, around) = (self.shown, self.shown.around);
        let none = decorate::Words::default();
        let bare = decorate::Words {
            prefix: Some(Vec::new()),
            suffix: Some(Vec::new()),
            ..decorate::Words::default()
        };
        Ok(match placeholder {
            [b'd', ..] => (1, around.names()?.write(out, shown.oid, &none)).0,
            [b'D', ..] => (1, around.names()?.write(out, shown.oid, &bare)).0,
            [b'S', ..] => match &around.source {
                Source::Named(name) => (1, out.extend_from_slice(name.as_bytes())).0,
                Source::Untold => 0,
                Source::Sides(sides) => match around.repo {
                    Some(repo) => {
                        let name = sides.name(repo, shown.oid)?;
                        (1, out.extend_from_slice(name.as_bytes())).0
                    }
                    None => 0,
                },
            },
            [b'N', ..] => match around.note(shown.oid)? {
                Some(note) => (1, out.extend_from_slice(&note)).0,
                None => 0,
            },
            // no log of alt walks a reflog
            [b'g', b'd' | b'D' | b's' | b'n' | b'N' | b'e' | b'E', ..] => 2,
            // no signature is checked: every commit is as one without
            [b'G', b'?', ..] => (2, out.push(b'N')).0,
            [b'G', b'T', ..] => (2, out.extend_from_slice(b"undefined")).0,
            [b'G', b'G' | b'S' | b'K' | b'F' | b'P', ..] => 2,
            [b'(', ..] => self.in_parentheses(out, placeholder)?,
            _ => 0,
        })
    }

    /// A placeholder with its name and its options in parentheses.
    fn in_parentheses(&self, out: &mut Vec<u8>, placeholder: &[u8]) -> Res<usize> {
        let (shown, around) = (self.shown, self.shown.around);
        let taken = |name: &[u8], options: usize| name.len() + options;
        if let Some(rest) = placeholder.strip_prefix(b"(trailers") {
            let Some((options, read)) = options::trailers(rest) else {
                return Ok(0);
            };
            trailers::write(out, from_subject(self.message), &options);
            return Ok(taken(b"(trailers", read));
        }
        if let Some(rest) = placeholder.strip_prefix(b"(decorate") {
            let Some((words, read)) = options::decorations(rest) else {
                return Ok(0);
            };
            around.names()?.write(out, shown.oid, &words);
            return Ok(taken(b"(decorate", read));
        }
        if let Some(rest) = placeholder.strip_prefix(b"(describe") {
            let Some((options, read)) = options::describe(rest) else {
                return Ok(0);
            };
            out.extend_from_slice(around.described(shown.oid, &options)?.as_bytes());
            return Ok(taken(b"(describe", read));
        }
        Ok(0)
    }
}
