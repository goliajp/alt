use super::*;
use crate::browse::bounds_tests::{DIRECTORY, FILE};
use crate::browse::made::Made;
use std::sync::atomic::Ordering::Relaxed;

#[test]
fn bytes_are_told_as_an_image_as_text_or_as_a_file_to_keep_by_what_they_are() {
    let told = |bytes: &[u8]| told_as(bytes, true);
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    assert_eq!(told(png), ("image/png", true));
    assert_eq!(told(b"\xff\xd8\xff\xe0\0\x10JFIF"), ("image/jpeg", true));
    assert_eq!(told(b"GIF89a\x01\0\x01\0"), ("image/gif", true));
    assert_eq!(told(b"GIF87a\x01\0\x01\0"), ("image/gif", true));
    assert_eq!(told(b"RIFF\x24\0\0\0WEBPVP8 "), ("image/webp", true));
    let text = ("text/plain; charset=utf-8", true);
    assert_eq!(told("fn main() {}\n\u{4e2d}\n".as_bytes()), text);
    assert_eq!(told(b""), text);
    // what a browser would run or lay out is text here, an SVG among it
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
    assert_eq!(told(svg), text);
    assert_eq!(told(b"<!doctype html><script>alert(1)</script>"), text);
    // an image by its name alone, and what only begins like one
    let kept = ("application/octet-stream", false);
    assert_eq!(told(b"\x89PNG\r\n"), kept);
    assert_eq!(told(b"RIFF\x24\0\0\0WAVEfmt "), kept);
    assert_eq!(told(b"caf\xe9\n"), kept);
    assert_eq!(told(b"text\0with a nul"), kept);
    assert_eq!(told(b"%PDF-1.7\n\xe2\xe3\xcf\xd3"), kept);
    // a character the beginning of a longer file ends within is text still,
    // and one that ends the file so is none
    let cut = &"a\u{4e2d}".as_bytes()[..3];
    assert_eq!(told_as(cut, false), text);
    assert_eq!(told_as(cut, true), kept);
    assert_eq!(told_as(b"caf\xe9\n", false), kept);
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

const OID: &str = "0123456789abcdef0123456789abcdef01234567";
fn header(answer: &Answer, name: &str) -> Option<String> {
    let found = answer.headers.iter().find(|(key, _)| *key == name);
    found.map(|(_, value)| value.clone())
}
/// all an answer is sent with, after which its place is given up
fn sent(answer: Answer) -> Vec<u8> {
    let body = answer.body;
    let mut all = body.head;
    if let Some(rest) = body.rest {
        let left = body.len - all.len() as u64;
        rest.take(left).read_to_end(&mut all).unwrap();
    }
    assert_eq!(all.len() as u64, body.len);
    all
}
fn conditions(set: impl FnOnce(&mut Conditions)) -> Conditions {
    let mut asked = Conditions::default();
    set(&mut asked);
    asked
}

/// a commit with files of some sizes, each of bytes that tell where they are
struct Files {
    made: Made,
    commit: ObjectId,
    large: Arc<Costly>,
}
fn bytes(len: usize) -> Vec<u8> {
    (0..len).map(|at| b'a' + (at % 23) as u8).collect()
}
const SIZES: [(&[u8], usize); 4] = [
    (b"ten", 10),
    (b"long", 3 * BEGINNING + 5),
    (b"large", LARGE as usize),
    (b"under", LARGE as usize - 1),
];
impl Files {
    fn new() -> Self {
        let made = Made::default();
        let files = SIZES.map(|(name, len)| (FILE, name, made.blob(&bytes(len))));
        let mut files = files.to_vec();
        files.push((FILE, b"empty", made.blob(b"")));
        files.sort_by_key(|file| file.1);
        let commit = made.commit(made.tree(&files), &[], b"files\n");
        let large = Arc::new(Costly::of(6));
        Files {
            made,
            commit,
            large,
        }
    }
    fn at(&self, path: &[u8], asked: &Conditions) -> Result<Answer> {
        let beside = (&self.large, "account");
        of(&self.made, (self.commit, None), path, asked, beside)
    }
    fn tag(&self, path: &[u8]) -> String {
        header(&self.at(path, &Conditions::default()).unwrap(), "ETag").unwrap()
    }
}

#[test]
fn a_file_is_given_under_headers_that_keep_it_from_running_and_asked_of_again_each_time() {
    let files = Files::new();
    let whole = files.at(b"ten", &Conditions::default()).unwrap();
    assert_eq!(whole.status, 200);
    assert_eq!(whole.content_type, Some("text/plain; charset=utf-8"));
    assert_eq!(
        header(&whole, "Cache-Control").unwrap(),
        "private, no-cache"
    );
    let policy = header(&whole, "Content-Security-Policy").unwrap();
    assert_eq!(policy, "sandbox; default-src 'none'");
    assert_eq!(header(&whole, "Accept-Ranges").unwrap(), "bytes");
    let held = header(&whole, "Content-Disposition").unwrap();
    assert_eq!(held, "inline; filename*=UTF-8''ten");
    assert_eq!(sent(whole), bytes(10));
    let empty = files.at(b"empty", &Conditions::default()).unwrap();
    assert_eq!((empty.status, empty.body.len), (200, 0));
    assert_eq!(empty.content_type, Some("text/plain; charset=utf-8"));
}

#[test]
fn one_who_has_the_file_is_told_so_under_the_headers_it_was_given_with_and_nothing_is_read() {
    let files = Files::new();
    let tag = files.tag(b"long");
    let (opened, read) = (files.made.opened.get(), files.made.read.load(Relaxed));
    let has = conditions(|asked| asked.none_match = Some(format!("W/{tag}")));
    let same = files.at(b"long", &has).unwrap();
    assert_eq!((same.status, same.body.len), (304, 0));
    assert!(same.body.rest.is_none() && same.content_type.is_none());
    // what an answer with the file would say of how it is kept, and no more
    assert_eq!(header(&same, "ETag"), Some(tag.clone()));
    assert_eq!(header(&same, "Cache-Control").unwrap(), "private, no-cache");
    assert_eq!(header(&same, "Content-Disposition"), None);
    assert_eq!(header(&same, "Content-Range"), None);
    let unmet = conditions(|asked| asked.if_match = Some("\"another\"".into()));
    let unmet = files.at(b"long", &unmet).unwrap();
    assert_eq!((unmet.status, unmet.body.len), (412, 0));
    let beyond = conditions(|asked| asked.range = Some("bytes=999999-".into()));
    let beyond = files.at(b"long", &beyond).unwrap();
    assert_eq!((beyond.status, beyond.body.len), (416, 0));
    let all = format!("bytes */{}", 3 * BEGINNING + 5);
    assert_eq!(header(&beyond, "Content-Range").unwrap(), all);
    // the commit and its tree were opened for each, and nothing of the file
    let after = files.made.opened.get();
    assert_eq!(after.0 - opened.0, 6);
    assert!(after.1 - opened.1 < 3 * 1024);
    assert!(files.made.read.load(Relaxed) - read < 3 * 1024);
}

#[test]
fn a_part_is_given_of_the_file_it_was_asked_of_wherever_in_it_the_part_is() {
    let files = Files::new();
    let (len, tag) = (3 * BEGINNING + 5, files.tag(b"long"));
    let all = bytes(len);
    let b = BEGINNING;
    for (first, last) in [
        (0, 0),
        (2, 4),
        (0, b - 1),
        (b - 2, b + 2),
        (b, b),
        (b + 7, 2 * b + 9),
        (len - 1, len - 1),
        (0, len - 1),
    ] {
        let asked = conditions(|asked| {
            asked.range = Some(format!("bytes={first}-{last}"));
            asked.if_range = Some(tag.clone());
        });
        let part = files.at(b"long", &asked).unwrap();
        assert_eq!(part.status, 206, "{first}-{last}");
        let range = format!("bytes {first}-{last}/{len}");
        assert_eq!(header(&part, "Content-Range").unwrap(), range);
        assert_eq!(part.content_type, Some("text/plain; charset=utf-8"));
        assert_eq!(part.body.len as usize, last - first + 1);
        assert_eq!(sent(part), all[first..=last], "{first}-{last}");
    }
    // a part asked of another file than this is answered with this file
    let other = conditions(|asked| {
        asked.range = Some("bytes=2-4".into());
        asked.if_range = Some("\"another\"".into());
    });
    let whole = files.at(b"long", &other).unwrap();
    assert_eq!((whole.status, whole.body.len as usize), (200, len));
    assert_eq!(header(&whole, "Content-Range"), None);
    assert_eq!(sent(whole), all);
}

#[test]
fn a_file_is_held_by_its_beginning_and_read_no_further_than_what_is_sent_of_it() {
    let files = Files::new();
    let read = || files.made.read.swap(0, Relaxed) as usize;
    files.at(b"empty", &Conditions::default()).unwrap();
    read();
    // all of it: the beginning is read for the answer, the rest as it is sent
    let whole = files.at(b"large", &Conditions::default()).unwrap();
    assert_eq!(whole.body.head.len(), BEGINNING);
    assert!(read() - BEGINNING < 3 * 1024);
    assert_eq!(sent(whole).len(), LARGE as usize);
    assert_eq!(read(), LARGE as usize - BEGINNING);
    // a part of it: read up to where the part begins, and to its end once sent
    let (first, last) = (5 * BEGINNING + 3, 5 * BEGINNING + 12);
    let asked = conditions(|asked| asked.range = Some(format!("bytes={first}-{last}")));
    let part = files.at(b"large", &asked).unwrap();
    assert!(part.body.head.is_empty());
    assert!(read() - first < 3 * 1024);
    assert_eq!(sent(part), bytes(LARGE as usize)[first..=last]);
    assert_eq!(read(), last - first + 1);
    // a part within the beginning has nothing more read for it
    let asked = conditions(|asked| asked.range = Some("bytes=1-3".into()));
    let part = files.at(b"large", &asked).unwrap();
    assert!(part.body.rest.is_none());
    assert_eq!(sent(part), b"bcd");
}

#[test]
fn a_large_file_takes_a_place_until_it_is_sent_and_a_smaller_one_and_one_not_read_take_none() {
    let files = Files::new();
    let none = Conditions::default();
    let part = conditions(|asked| asked.range = Some("bytes=0-0".into()));
    let (first, second) = (
        files.at(b"large", &none).unwrap(),
        files.at(b"large", &part).unwrap(),
    );
    assert!(first.place.is_some() && second.place.is_some());
    // an account has two given at once, whatever part of them is asked for
    for asked in [&none, &part] {
        assert!(matches!(files.at(b"large", asked), Err(Error::Busy(_))));
    }
    // a file under that size, and a large one nothing is read of, are given beside them
    let under = files.at(b"under", &none).unwrap();
    assert!(under.place.is_none() && under.status == 200);
    let tag = header(&first, "ETag").unwrap();
    let has = conditions(|asked| asked.none_match = Some(tag));
    assert_eq!(files.at(b"large", &has).unwrap().status, 304);
    let beyond = conditions(|asked| asked.range = Some("bytes=99999999-".into()));
    assert_eq!(files.at(b"large", &beyond).unwrap().status, 416);
    // the pages that take work have places of their own
    let pages = Arc::new(Costly::of(6));
    let _page = (
        pages.begin("account").unwrap(),
        pages.begin("account").unwrap(),
    );
    // sent or given up, the place is another's
    drop(first);
    let third = files.at(b"large", &none).unwrap();
    assert!(third.place.is_some());
}

#[test]
fn what_is_no_file_and_a_file_too_large_have_no_bytes_given() {
    let made = Made::default();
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
    let places = Arc::new(Costly::of(6));
    let at = |path: &[u8], asked: &Conditions| {
        of(&made, (commit, None), path, asked, (&places, "account"))
    };
    let none = Conditions::default();
    assert_eq!(sent(at(b"dir/file", &none).unwrap()), b"small\n");
    assert_eq!(at(b"most", &none).unwrap().body.len, RAW);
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
    let part = conditions(|asked| asked.range = Some("bytes=0-9".into()));
    let has = conditions(|asked| asked.none_match = Some(format!("\"{large}\"")));
    let opened = made.opened.get();
    for asked in [&none, &part, &has] {
        assert!(matches!(at(b"large", asked), Err(Error::Limit(_))));
    }
    // refused by its size, with the commit and its tree read and nothing of the file
    assert!(made.opened.get().1 - opened.1 < 3 * 1024);
}
