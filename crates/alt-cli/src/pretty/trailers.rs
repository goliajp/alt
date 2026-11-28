//! `%(trailers)`: the lines a message ends with that say who signed it
//! off and the like, found and laid out as git finds and lays them out.

use super::pad::{is_space, kept_len, trimmed};

/// The prefixes of the lines git itself ends a message with.
const GENERATED: [&[u8]; 2] = [b"Signed-off-by: ", b"(cherry picked from commit "];

fn blank(line: &[u8]) -> bool {
    line.iter().all(|b| is_space(*b))
}

/// Where the key of a trailer ends in `line`: at its `:`, which only
/// letters, digits and `-` and then white space come before.
fn separator(line: &[u8]) -> Option<usize> {
    let mut spaced = false;
    for (at, c) in line.iter().enumerate() {
        match c {
            b':' => return Some(at),
            _ if !spaced && (c.is_ascii_alphanumeric() || *c == b'-') => {}
            b' ' | b'\t' if at != 0 => spaced = true,
            _ => break,
        }
    }
    None
}

/// The lines of `text`, each with where it starts.
fn lines(text: &[u8]) -> Vec<(usize, &[u8])> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive(|b| *b == b'\n') {
        found.push((at, line));
        at += line.len();
    }
    found
}

/// Where the message ends for its trailers: before the comment lines
/// and the blank ones it ends with.
fn end_of_message(message: &[u8]) -> usize {
    let (mut comments, mut conflicts) = (None, false);
    for (at, line) in lines(message) {
        if line.starts_with(b"#") || line == b"\n" {
            comments.get_or_insert(at);
        } else if line == b"Conflicts:\n" {
            conflicts = true;
            comments.get_or_insert(at);
        } else if !(conflicts && line.starts_with(b"\t")) {
            (comments, conflicts) = (None, false);
        }
    }
    comments.unwrap_or(message.len())
}

/// Where the trailers start in `message`, which ends where they end:
/// after the last blank line, where what follows it is trailers only, or
/// has a line of git's own and a quarter of trailers at least.
fn block_start(message: &[u8]) -> usize {
    let lines = lines(message);
    let title = lines.iter().position(|(_, line)| blank(line));
    let Some(title) = title else {
        return message.len();
    };
    let (mut only_spaces, mut recognized) = (true, false);
    let (mut trailers, mut others, mut continuations) = (0, 0, 0);
    for (at, line) in lines[title..].iter().rev() {
        if line.starts_with(b"#") {
            others += continuations;
            continuations = 0;
            continue;
        }
        if blank(line) {
            if only_spaces {
                continue;
            }
            others += continuations;
            let found = (recognized && trailers * 3 >= others) || (trailers > 0 && others == 0);
            return match found {
                true => at + line.len(),
                false => message.len(),
            };
        }
        only_spaces = false;
        if GENERATED.iter().any(|prefix| line.starts_with(prefix)) {
            (trailers, continuations, recognized) = (trailers + 1, 0, true);
        } else if separator(line).is_some_and(|at| at >= 1) && !is_space(line[0]) {
            (trailers, continuations) = (trailers + 1, 0);
        } else if is_space(line[0]) {
            continuations += 1;
        } else {
            others += 1 + continuations;
            continuations = 0;
        }
    }
    message.len()
}

/// How `%(trailers:...)` lays the trailers out.
#[derive(Default)]
pub(super) struct Options {
    /// the keys asked for; every key where there is none
    pub(super) keys: Vec<Vec<u8>>,
    pub(super) only: bool,
    pub(super) unfold: bool,
    pub(super) key_only: bool,
    pub(super) value_only: bool,
    pub(super) separator: Option<Vec<u8>>,
    pub(super) key_value_separator: Option<Vec<u8>>,
}

impl Options {
    fn plain(&self) -> bool {
        let separated = self.separator.is_some() || self.key_value_separator.is_some();
        let cut = self.only || self.unfold || self.key_only || self.value_only;
        self.keys.is_empty() && !separated && !cut
    }
}

/// A value on one line: each line break in it and the white space after
/// it made one space.
fn unfolded(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < value.len() {
        let c = value[at];
        at += 1;
        if c != b'\n' {
            out.push(c);
            continue;
        }
        at += value[at..].iter().take_while(|b| is_space(**b)).count();
        out.push(b' ');
    }
    trimmed(&out).to_vec()
}

/// Adds the trailers of `message`, the subject and all after it, to `out`.
pub(super) fn write(out: &mut Vec<u8>, message: &[u8], options: &Options) {
    let end = end_of_message(message);
    let start = block_start(&message[..end]);
    let block = &message[start..end];
    if options.plain() {
        return out.extend_from_slice(block);
    }
    // a line that starts with white space goes on with the trailer before it
    let mut items: Vec<Vec<u8>> = Vec::new();
    let mut last_is_trailer = false;
    for (_, line) in lines(block) {
        match items.last_mut() {
            Some(last) if last_is_trailer && is_space(line[0]) => last.extend_from_slice(line),
            _ => {
                last_is_trailer = separator(line).is_some_and(|at| at >= 1);
                items.push(line.to_vec());
            }
        }
    }
    let from = out.len();
    let trim = |text: &[u8]| trimmed(text).to_vec();
    for item in items.iter().filter(|item| !item.starts_with(b"#")) {
        let key = separator(item).filter(|at| *at >= 1 && !is_space(item[0]));
        if let Some(at) = key {
            let (key, value) = (trim(&item[..at]), trim(&item[at + 1..]));
            let asked = |asked: &Vec<u8>| asked.eq_ignore_ascii_case(&key);
            if !options.keys.is_empty() && !options.keys.iter().any(asked) {
                continue;
            }
            let value = if options.unfold {
                unfolded(&value)
            } else {
                value
            };
            if let Some(separator) = options.separator.as_ref().filter(|_| out.len() != from) {
                out.extend_from_slice(separator);
            }
            if !options.value_only {
                out.extend_from_slice(&key);
            }
            if !options.key_only && !options.value_only {
                match &options.key_value_separator {
                    Some(between) => out.extend_from_slice(between),
                    None => out.extend_from_slice(b": "),
                }
            }
            if !options.key_only {
                out.extend_from_slice(&value);
            }
            if options.separator.is_none() {
                out.push(b'\n');
            }
        } else if !options.only {
            if let Some(separator) = options.separator.as_ref().filter(|_| out.len() != from) {
                out.extend_from_slice(separator);
            }
            out.extend_from_slice(item.strip_suffix(b"\n").unwrap_or(item));
            match options.separator {
                Some(_) => out.truncate(kept_len(out, is_space)),
                None => out.push(b'\n'),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MESSAGE: &[u8] = b"subject\n\nbody\n\nSigned-off-by: A <a@e>\nReviewed-by: B\n  <b@e>\n";

    fn laid(options: Options) -> String {
        let mut out = Vec::new();
        write(&mut out, MESSAGE, &options);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn trailers_are_the_last_paragraph_of_keys_and_values() {
        assert_eq!(
            laid(Options::default()),
            "Signed-off-by: A <a@e>\nReviewed-by: B\n  <b@e>\n"
        );
        let unfold = Options {
            unfold: true,
            ..Options::default()
        };
        assert_eq!(
            laid(unfold),
            "Signed-off-by: A <a@e>\nReviewed-by: B <b@e>\n"
        );
        let one = Options {
            keys: vec![b"reviewed-by".to_vec()],
            value_only: true,
            unfold: true,
            ..Options::default()
        };
        assert_eq!(laid(one), "B <b@e>\n");
        let mut out = Vec::new();
        write(
            &mut out,
            b"subject\n\nbody: not\nall trailers\n",
            &Options::default(),
        );
        assert_eq!(out, b"");
    }
}
