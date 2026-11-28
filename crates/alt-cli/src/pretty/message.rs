//! The parts of a commit message: its subject, its body, and the subject
//! as a name for a file.

use alt_bytes::ByteSlice;

/// A line that is empty or of white space only.
fn blank(line: &[u8]) -> bool {
    line.trim_end().is_empty()
}

/// Takes the first line of `rest` off it, its newline with it.
fn next_line<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let text = *rest;
    if text.is_empty() {
        return None;
    }
    let end = text.find_byte(b'\n').map_or(text.len(), |at| at + 1);
    *rest = &text[end..];
    Some(&text[..end])
}

/// `message` from its first line that is not blank on.
pub(super) fn from_subject(message: &[u8]) -> &[u8] {
    let mut rest = message;
    let mut at = rest;
    while let Some(line) = next_line(&mut at) {
        if !blank(line) {
            break;
        }
        rest = at;
    }
    rest
}

/// The subject of a message, its first paragraph on one line, and the
/// body, what follows the blank lines after it.
pub(crate) fn subject(message: &[u8]) -> (Vec<u8>, &[u8]) {
    let mut subject = Vec::new();
    let mut rest = from_subject(message);
    let mut at = rest;
    while let Some(line) = next_line(&mut at) {
        if blank(line) {
            break;
        }
        if !subject.is_empty() {
            subject.push(b' ');
        }
        subject.extend_from_slice(line.trim_end());
        rest = at;
    }
    (subject, from_subject(rest))
}

/// The first line of a subject as a name for a file: runs of what is no
/// letter, digit, `.` or `_` made one `-`, and none at its ends.
pub(super) fn sanitized(line: &[u8]) -> Vec<u8> {
    let title = |c: u8| c.is_ascii_alphanumeric() || c == b'.' || c == b'_';
    let mut out = Vec::new();
    // 2 before the first character kept, 1 after something left out
    let mut space = 2;
    let mut at = 0;
    while at < line.len() {
        let c = line[at];
        at += 1;
        if !title(c) {
            space |= 1;
            continue;
        }
        if space == 1 {
            out.push(b'-');
        }
        space = 0;
        out.push(c);
        if c == b'.' {
            at += line[at..].iter().take_while(|c| **c == b'.').count();
        }
    }
    let kept = super::pad::kept_len(&out, |c| c == b'.' || c == b'-');
    out.truncate(kept);
    out
}
