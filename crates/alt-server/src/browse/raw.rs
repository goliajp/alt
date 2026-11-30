//! The bytes of a file as a ref or a commit has it at a path, for a browser
//! to show as they are: an image as that image, text as plain text, anything
//! else as a file to keep. Nothing of a repository is given as a document or
//! a script, whatever it holds.
use super::listing::{kind, resolved};
use super::reader::{Objects, Stored};
use super::trees::Trees;
use super::{Reader, path_bytes};
use alt_git_codec::ObjectId;
use alt_server_store::{Credential, Error, Result, Store};
use std::sync::atomic::AtomicBool;

/// A file larger than this is not given here: it is downloaded.
pub(super) const RAW: u64 = 16 * 1024 * 1024;

/// what a request says of what it has already and of the part it wants
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conditions {
    pub none_match: Option<String>,
    pub range: Option<String>,
    pub if_range: Option<String>,
}

/// what a request for the bytes of a file is answered with
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub content_type: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

/// The type the bytes are given as and whether a browser shows them in
/// place: one of four kinds of image by how it begins, text where all of it
/// is UTF-8 and a page holds it to be text, and else bytes to keep. An SVG is
/// text: it is given as that and never as an image.
pub(super) fn told_as(bytes: &[u8]) -> (&'static str, bool) {
    let image = match bytes {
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
    match image {
        Some(image) => (image, true),
        None if !crate::compared::binary(bytes) && std::str::from_utf8(bytes).is_ok() => {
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

/// the part of a file a request wants
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Part {
    Whole,
    /// from a byte to another, both counted
    Within(usize, usize),
    /// nothing of the file is where the request says
    Beyond,
}

/// The part `range` asks for of a file of `len` bytes. One run of bytes is
/// given; a request for several, or one that is written as none is, is
/// answered with the whole file.
pub(super) fn part(range: &str, len: usize) -> Part {
    let Some(run) = range.trim().strip_prefix("bytes=") else {
        return Part::Whole;
    };
    let Some((first, last)) = run.trim().split_once('-') else {
        return Part::Whole;
    };
    let number = |text: &str| -> Option<usize> {
        (!text.is_empty() && text.len() <= 18 && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().ok())?
    };
    match (
        number(first),
        number(last),
        first.is_empty(),
        last.is_empty(),
    ) {
        // the last so many bytes
        (None, Some(count), true, _) if count > 0 && len > 0 => {
            Part::Within(len.saturating_sub(count), len - 1)
        }
        (None, Some(_), true, _) => Part::Beyond,
        (Some(first), _, ..) if first >= len => Part::Beyond,
        (Some(first), None, _, true) => Part::Within(first, len - 1),
        (Some(first), Some(last), ..) if first <= last => Part::Within(first, last.min(len - 1)),
        _ => Part::Whole,
    }
}

/// whether `listed`, as `If-None-Match` or `If-Range` says it, names `tag`
fn names(listed: &str, tag: &str) -> bool {
    (listed.split(',').map(str::trim))
        .any(|one| one == "*" || one.strip_prefix("W/").unwrap_or(one) == tag)
}

/// The answer to a request for a file that was found: `oid` is its id and
/// `read` gives its bytes, which are not read for one who has them already.
pub(super) fn answered(
    (oid, path, fixed): (ObjectId, &[u8], bool),
    asked: &Conditions,
    read: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<Answer> {
    let tag = format!("\"{oid}\"");
    // what a commit has at a path never changes; what a ref has does
    let kept = match fixed {
        true => "private, max-age=31536000, immutable",
        false => "private, no-cache",
    };
    let mut headers = vec![
        ("ETag", tag.clone()),
        ("Cache-Control", kept.to_owned()),
        (
            "Content-Security-Policy",
            "sandbox; default-src 'none'".to_owned(),
        ),
        ("Accept-Ranges", "bytes".to_owned()),
    ];
    if (asked.none_match.as_deref()).is_some_and(|listed| names(listed, &tag)) {
        return Ok(Answer {
            status: 304,
            content_type: "text/plain; charset=utf-8",
            headers,
            body: Vec::new(),
        });
    }
    let mut body = read()?;
    let (content_type, inline) = told_as(&body);
    headers.push(("Content-Disposition", disposition(path, inline)));
    let current = (asked.if_range.as_deref()).is_none_or(|listed| names(listed, &tag));
    let part = match (&asked.range, current) {
        (Some(range), true) => part(range, body.len()),
        _ => Part::Whole,
    };
    let status = match part {
        Part::Whole => 200,
        Part::Within(first, last) => {
            headers.push((
                "Content-Range",
                format!("bytes {first}-{last}/{}", body.len()),
            ));
            body.truncate(last + 1);
            body.drain(..first);
            206
        }
        Part::Beyond => {
            headers.push(("Content-Range", format!("bytes */{}", body.len())));
            body.clear();
            416
        }
    };
    Ok(Answer {
        status,
        content_type,
        headers,
        body,
    })
}

/// The answer for the file `commit` has at `path` among `objects`. A
/// directory, a link and a commit of another repository are no file, and a
/// file larger than [`RAW`] is not given, whole or in part.
pub(super) fn of(
    objects: &dyn Objects,
    (commit, gone): (ObjectId, Option<&AtomicBool>),
    (path, fixed): (&[u8], bool),
    asked: &Conditions,
) -> Result<Answer> {
    let mut reader = Reader::new(objects, gone);
    let (_, read) = reader.commit(commit)?;
    let root = read.tree().ok_or(Error::Integrity("commit tree"))?;
    let (oid, mode) = (Trees::default().at(&mut reader, root, path)?)
        .ok_or(Error::Precondition("tree path absent"))?;
    if kind(mode) != "blob" {
        return Err(Error::Precondition("tree path is not a file"));
    }
    if reader.sized(oid)?.1 > RAW {
        return Err(Error::Limit("raw file bytes"));
    }
    answered((oid, path, fixed), asked, || {
        let read = reader.within(oid, RAW)?;
        Ok(read.ok_or(Error::Limit("raw file bytes"))?.1)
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
    asked: &Conditions,
) -> Result<Answer> {
    let raw_path = path_bytes(path)?;
    let (view, reference, commit) = resolved(store, credential, repository, (name, gone))?;
    let at = (&raw_path[..], reference.is_none());
    of(&Stored(store, &view), (commit, gone), at, asked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_told_as_an_image_as_text_or_as_a_file_to_keep_by_what_they_are() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        assert_eq!(told_as(png), ("image/png", true));
        assert_eq!(told_as(b"\xff\xd8\xff\xe0\0\x10JFIF"), ("image/jpeg", true));
        assert_eq!(told_as(b"GIF89a\x01\0\x01\0"), ("image/gif", true));
        assert_eq!(told_as(b"GIF87a\x01\0\x01\0"), ("image/gif", true));
        assert_eq!(told_as(b"RIFF\x24\0\0\0WEBPVP8 "), ("image/webp", true));
        let text = ("text/plain; charset=utf-8", true);
        assert_eq!(told_as("fn main() {}\n\u{4e2d}\n".as_bytes()), text);
        assert_eq!(told_as(b""), text);
        // what a browser would run or lay out is text here, an SVG among it
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
        assert_eq!(told_as(svg), text);
        assert_eq!(told_as(b"<!doctype html><script>alert(1)</script>"), text);
        // an image by its name alone, and what only begins like one
        let kept = ("application/octet-stream", false);
        assert_eq!(told_as(b"\x89PNG\r\n"), kept);
        assert_eq!(told_as(b"RIFF\x24\0\0\0WAVEfmt "), kept);
        assert_eq!(told_as(b"caf\xe9\n"), kept);
        assert_eq!(told_as(b"text\0with a nul"), kept);
        assert_eq!(told_as(b"%PDF-1.7\n\xe2\xe3\xcf\xd3"), kept);
    }

    #[test]
    fn a_file_is_named_by_the_last_part_of_its_path_with_nothing_a_header_reads_otherwise() {
        assert_eq!(
            disposition(b"docs/logo.png", true),
            "inline; filename*=UTF-8''logo.png"
        );
        assert_eq!(
            disposition("\u{4e2d}/a b\"; x=\r\n.bin".as_bytes(), false),
            "attachment; filename*=UTF-8''a%20b%22%3B%20x%3D%0D%0A.bin"
        );
        assert_eq!(
            disposition(b"caf\xe9", false),
            "attachment; filename*=UTF-8''caf%E9"
        );
    }

    #[test]
    fn one_run_of_the_bytes_of_a_file_is_given_and_none_past_its_end() {
        use Part::*;
        assert_eq!(part("bytes=0-3", 10), Within(0, 3));
        assert_eq!(part("bytes=4-", 10), Within(4, 9));
        assert_eq!(part("bytes=-3", 10), Within(7, 9));
        assert_eq!(part("bytes=-30", 10), Within(0, 9));
        assert_eq!(part("bytes=2-99", 10), Within(2, 9));
        assert_eq!(part("bytes=9-9", 10), Within(9, 9));
        for beyond in ["bytes=10-", "bytes=10-12", "bytes=-0"] {
            assert_eq!(part(beyond, 10), Beyond, "{beyond}");
        }
        assert_eq!(part("bytes=0-", 0), Beyond);
        assert_eq!(part("bytes=-1", 0), Beyond);
        for whole in [
            "bytes=0-1,4-5",
            "bytes=5-2",
            "lines=0-3",
            "bytes=a-b",
            "bytes=-",
            "bytes=",
            "bytes=1",
            "bytes=99999999999999999999-",
        ] {
            assert_eq!(part(whole, 10), Whole, "{whole}");
        }
    }

    const OID: &str = "0123456789abcdef0123456789abcdef01234567";
    fn header(answer: &Answer, name: &str) -> Option<String> {
        let found = answer.headers.iter().find(|(key, _)| *key == name);
        found.map(|(_, value)| value.clone())
    }
    fn ask(fixed: bool, asked: Conditions) -> Answer {
        let read = || Ok(b"0123456789".to_vec());
        answered((OID.parse().unwrap(), b"dir/file.txt", fixed), &asked, read).unwrap()
    }

    #[test]
    fn a_file_is_given_under_headers_that_keep_it_from_running_and_is_not_read_for_one_who_has_it()
    {
        let tag = format!("\"{OID}\"");
        let whole = ask(true, Conditions::default());
        assert_eq!((whole.status, &whole.body[..]), (200, &b"0123456789"[..]));
        assert_eq!(whole.content_type, "text/plain; charset=utf-8");
        assert_eq!(header(&whole, "ETag"), Some(tag.clone()));
        let kept = header(&whole, "Cache-Control").unwrap();
        assert_eq!(kept, "private, max-age=31536000, immutable");
        let policy = header(&whole, "Content-Security-Policy").unwrap();
        assert_eq!(policy, "sandbox; default-src 'none'");
        assert_eq!(header(&whole, "Accept-Ranges").unwrap(), "bytes");
        let moving = ask(false, Conditions::default());
        let kept = header(&moving, "Cache-Control").unwrap();
        assert_eq!(kept, "private, no-cache");
        // one who has it is told so, and nothing is read for that
        let has = [
            tag.clone(),
            format!("W/{tag}"),
            format!("\"x\", {tag}"),
            "*".into(),
        ];
        for listed in has {
            let asked = Conditions {
                none_match: Some(listed),
                ..Conditions::default()
            };
            let unread = || -> Result<Vec<u8>> { panic!("read for one who has it") };
            let same = answered((OID.parse().unwrap(), b"f", false), &asked, unread).unwrap();
            assert_eq!((same.status, same.body.len()), (304, 0));
            assert_eq!(header(&same, "ETag"), Some(tag.clone()));
        }
        let other = Conditions {
            none_match: Some("\"another\"".into()),
            ..Conditions::default()
        };
        assert_eq!(ask(true, other).status, 200);
    }

    #[test]
    fn a_part_is_given_of_the_file_it_was_asked_of_and_of_no_other() {
        let tag = format!("\"{OID}\"");
        let ranged = |range: &str, if_range: Option<&str>| {
            let asked = Conditions {
                range: Some(range.into()),
                if_range: if_range.map(str::to_owned),
                none_match: None,
            };
            ask(true, asked)
        };
        let part = ranged("bytes=2-4", None);
        assert_eq!((part.status, &part.body[..]), (206, &b"234"[..]));
        assert_eq!(header(&part, "Content-Range").unwrap(), "bytes 2-4/10");
        assert_eq!(ranged("bytes=2-4", Some(&tag)).status, 206);
        // a part asked of another file than this is answered with this file
        let whole = ranged("bytes=2-4", Some("\"another\""));
        assert_eq!((whole.status, whole.body.len()), (200, 10));
        let beyond = ranged("bytes=10-", None);
        assert_eq!((beyond.status, beyond.body.len()), (416, 0));
        assert_eq!(header(&beyond, "Content-Range").unwrap(), "bytes */10");
    }

    #[test]
    fn what_is_no_file_and_a_file_too_large_have_no_bytes_given() {
        use crate::browse::bounds_tests::{DIRECTORY, FILE};
        let made = crate::browse::made::Made::default();
        let (small, large) = (
            made.blob(b"small\n"),
            made.blob(&vec![b'a'; RAW as usize + 1]),
        );
        let most = made.blob(&vec![b'a'; RAW as usize]);
        let inner = made.tree(&[(FILE, b"file", small)]);
        let tree = made.tree(&[
            (DIRECTORY, b"dir", inner),
            (FILE, b"large", large),
            ("120000", b"link", small),
            (FILE, b"most", most),
            ("160000", b"other", OID.parse().unwrap()),
        ]);
        let commit = made.commit(tree, &[], b"one of each\n");
        let at = |path: &[u8], asked: &Conditions| of(&made, (commit, None), (path, true), asked);
        let none = Conditions::default();
        assert_eq!(at(b"dir/file", &none).unwrap().body, b"small\n");
        assert_eq!(at(b"most", &none).unwrap().body.len(), RAW as usize);
        for path in [
            &b"dir"[..],
            b"link",
            b"other",
            b"",
            b"absent",
            b"dir/file/x",
        ] {
            assert!(matches!(at(path, &none), Err(Error::Precondition(_))));
        }
        // one byte more than is given, whole, in part and to one who says to have it
        let part = Conditions {
            range: Some("bytes=0-9".into()),
            ..Conditions::default()
        };
        let has = Conditions {
            none_match: Some(format!("\"{large}\"")),
            ..Conditions::default()
        };
        let opened = made.opened.get();
        for asked in [&none, &part, &has] {
            assert!(matches!(at(b"large", asked), Err(Error::Limit(_))));
        }
        // refused by its size, with the commit and its tree read and nothing of the file
        assert!(made.opened.get().1 - opened.1 < 3 * 1024);
    }
}
