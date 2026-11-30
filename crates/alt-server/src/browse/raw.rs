//! The bytes of a file as a ref or a commit has it at a path, for a browser
//! to show as they are: an image as that image, text as plain text, anything
//! else as a file to keep. Nothing of a repository is given as a document or
//! a script, whatever it holds. The file is sent as it is read: what is held
//! of it at once is its beginning, by which it is told what it is.
use super::asked::{Conditions, Part, Wanted, wanted};
use super::listing::{kind, resolved};
use super::reader::{Objects, Stored};
use super::trees::Trees;
use super::{Costly, Place, Reader, path_bytes};
use alt_git_codec::ObjectId;
use alt_server_store::{Credential, Error, Result, Store};
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// A file larger than this is not given here: it is downloaded.
pub(super) const RAW: u64 = 16 * 1024 * 1024;
/// A file is told to be an image or text by this much of its beginning.
pub(super) const BEGINNING: usize = 64 * 1024;
/// A file of this many bytes or more takes one of the places large files are
/// given in at once, whatever part of it is asked for, until it is sent:
/// two for one account and half of the workers for all. A smaller one is
/// read and sent in the time a page is.
pub(super) const LARGE: u64 = 1024 * 1024;

/// How long an answer that holds such a place is sent for in all, by the
/// bytes it has: what a line of half a megabit a second, 64 KiB, takes for
/// them, and a minute at the least, which a short part asked of a large file
/// is sent in over any line that moves. A reader slower than that is let go
/// of and its place given to another: what keeps a response going while it
/// moves asks for a KiB a second, at which a file of 16 MiB held a place for
/// four hours and a half.
pub(super) fn allowed(bytes: u64) -> Duration {
    const RATE: u64 = 64 * 1024;
    Duration::from_secs(bytes.div_ceil(RATE).max(60))
}

/// the bytes an answer is sent with: those read already, then `rest` up to
/// `len` in all
pub struct Body {
    pub head: Vec<u8>,
    pub rest: Option<Box<dyn Read + Send + Sync>>,
    pub len: u64,
}
impl Body {
    fn none() -> Self {
        let (head, rest, len) = (Vec::new(), None, 0);
        Body { head, rest, len }
    }
}

/// what a request for the bytes of a file is answered with
pub struct Answer {
    pub status: u16,
    /// none where the answer has nothing of the file to tell the type of
    pub content_type: Option<&'static str>,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
    /// the place of a large file, held until the answer is sent, and how
    /// long it is sent for in all
    pub place: Option<(Place, Duration)>,
}

impl Answer {
    /// an answer with nothing of the file
    fn unread(status: u16, headers: Vec<(&'static str, String)>) -> Self {
        Answer {
            status,
            content_type: None,
            headers,
            body: Body::none(),
            place: None,
        }
    }
}

/// The headers every answer about a file of that tag has. A browser keeps
/// nothing of the file: what one who may read it no longer was shown is not
/// there to go back to, and who may read it is asked every time it is shown.
fn kept(tag: &str) -> Vec<(&'static str, String)> {
    let policy = "sandbox; default-src 'none'";
    vec![
        ("ETag", tag.to_owned()),
        ("Cache-Control", "no-store".to_owned()),
        ("Content-Security-Policy", policy.to_owned()),
        ("Accept-Ranges", "bytes".to_owned()),
    ]
}

/// The type bytes are given as and whether a browser shows them in place,
/// by the `beginning` of a file and whether that is all of it: one of four
/// kinds of image by how it begins, text where the beginning is UTF-8 and a
/// page holds it to be text, and else bytes to keep. An SVG is text: it is
/// given as that and never as an image.
pub(super) fn told_as(beginning: &[u8], all: bool) -> (&'static str, bool) {
    let image = match beginning {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    };
    // a character cut where the beginning ends is not one that is no text
    let text = || match std::str::from_utf8(beginning) {
        Ok(_) => true,
        Err(error) => !all && error.error_len().is_none(),
    };
    match image {
        Some(image) => (image, true),
        None if !crate::compared::binary(beginning) && text() => {
            ("text/plain; charset=utf-8", true)
        }
        None => ("application/octet-stream", false),
    }
}

/// How a browser is told to hold the file and under what name: the last
/// part of its path, every byte of it that is no letter, digit or one of
/// `-._` written by its number.
pub(super) fn disposition(path: &[u8], inline: bool) -> String {
    let name = path.rsplit(|b| *b == b'/').next().unwrap_or_default();
    let mut told = String::from(if inline { "inline" } else { "attachment" });
    told.push_str("; filename*=UTF-8''");
    for byte in name {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => {
                told.push(char::from(*byte))
            }
            byte => told.push_str(&format!("%{byte:02X}")),
        }
    }
    told
}

/// The bytes `first` to `last` of a file that is read from its start: its
/// beginning as it was read already, and what follows of it. What comes
/// before `first` is read past and not held.
fn run(
    mut beginning: Vec<u8>,
    mut rest: Box<dyn Read + Send + Sync>,
    (first, last): (u64, u64),
) -> Result<Body> {
    let (read, len) = (beginning.len() as u64, last - first + 1);
    if first >= read {
        let passed = std::io::copy(&mut (&mut rest).take(first - read), &mut std::io::sink())?;
        if passed != first - read {
            return Err(Error::Integrity("raw file bytes"));
        }
        beginning.clear();
    } else {
        beginning.truncate((last + 1).min(read) as usize);
        beginning.drain(..first as usize);
    }
    let rest = (len > beginning.len() as u64).then_some(rest);
    let head = beginning;
    Ok(Body { head, rest, len })
}

/// The file `commit` has at `path`, by its id and how long it is. A
/// directory, a link and a commit of another repository are no file, and a
/// file larger than [`RAW`] is not given, whole or in part.
fn file(reader: &mut Reader, commit: ObjectId, path: &[u8]) -> Result<(ObjectId, u64)> {
    let (_, read) = reader.commit(commit)?;
    let root = read.tree().ok_or(Error::Integrity("commit tree"))?;
    let (oid, mode) = (Trees::default().at(reader, root, path)?)
        .ok_or(Error::Precondition("tree path absent"))?;
    if kind(mode) != "blob" {
        return Err(Error::Precondition("tree path is not a file"));
    }
    let len = reader.sized(oid)?.1;
    if len > RAW {
        return Err(Error::Limit("raw file bytes"));
    }
    Ok((oid, len))
}

/// The answer for the file `commit` has at `path` among `objects`. Nothing
/// of the file is read for one who has it, or for a part it has none of. A
/// file of [`LARGE`] or more is given in a place of `large`, which is
/// `account`'s.
pub(super) fn of(
    objects: &dyn Objects,
    (commit, gone): (ObjectId, Option<&AtomicBool>),
    path: &[u8],
    asked: &Conditions,
    (large, account): (&Arc<Costly>, &str),
) -> Result<Answer> {
    let mut reader = Reader::new(objects, gone);
    let (oid, len) = file(&mut reader, commit, path)?;
    let tag = format!("\"{oid}\"");
    let (mut headers, unread) = (kept(&tag), Answer::unread);
    let part = match wanted(asked, &tag, len) {
        Wanted::Unmet => return Ok(unread(412, headers)),
        Wanted::Has => return Ok(unread(304, headers)),
        Wanted::Part(Part::Beyond) => {
            headers.push(("Content-Range", format!("bytes */{len}")));
            return Ok(unread(416, headers));
        }
        Wanted::Part(part) => part,
    };
    let place = (len >= LARGE).then(|| large.begin(account)).transpose()?;
    let mut rest = reader.opened(oid)?;
    let mut beginning = Vec::new();
    (&mut rest)
        .take(BEGINNING as u64)
        .read_to_end(&mut beginning)?;
    let (content_type, inline) = told_as(&beginning, beginning.len() as u64 == len);
    headers.push(("Content-Disposition", disposition(path, inline)));
    let (status, run) = match part {
        Part::Within(first, last) => {
            headers.push(("Content-Range", format!("bytes {first}-{last}/{len}")));
            (206, (first, last))
        }
        _ => (200, (0, len.max(1) - 1)),
    };
    let body = match len {
        0 => Body::none(),
        _ => self::run(beginning, rest, run)?,
    };
    let place = place.map(|place| (place, allowed(body.len)));
    Ok(Answer {
        status,
        content_type: Some(content_type),
        headers,
        body,
        place,
    })
}

/// The bytes of the file that the ref or the commit `name` has at `path`, to
/// one who is shown it as [`super::entry`] shows what is there.
pub fn raw(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (name, gone): (&str, Option<&AtomicBool>),
    path: &str,
    (asked, large, account): (&Conditions, &Arc<Costly>, &str),
) -> Result<Answer> {
    let raw_path = path_bytes(path)?;
    let (view, _, commit) = resolved(store, credential, repository, (name, gone))?;
    let objects = Stored(store, &view);
    of(&objects, (commit, gone), &raw_path, asked, (large, account))
}

#[cfg(test)]
#[path = "raw_tests.rs"]
mod tests;
