//! A service with a repository of one file of each kind pushed into it.
use super::super::*;
use crate::database::git::{identity, ok, text};
use std::io::Read;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";
const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>\n";
/// a commit of another repository, which nothing here leads to
pub(super) const ELSEWHERE: &str = "0123456789abcdef0123456789abcdef01234567";

pub(super) struct Told {
    pub(super) status: u16,
    headers: std::collections::BTreeMap<String, String>,
    pub(super) body: Vec<u8>,
}
impl Told {
    pub(super) fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
    pub(super) fn has(&self, name: &str) -> bool {
        self.headers.contains_key(name)
    }
}

pub(super) fn asked(
    server: &Running,
    query: &str,
    cookie: Option<&str>,
    with: &[(&str, &str)],
) -> Told {
    let url = format!(
        "{}/web/repositories/repository/source/content?{query}",
        server.url
    );
    let mut request = ureq::get(&url).timeout(Duration::from_secs(60));
    for (name, value) in with
        .iter()
        .chain(cookie.map(|cookie| ("Cookie", cookie)).iter())
    {
        request = request.set(name, value);
    }
    let response = match request.call() {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response,
        Err(error) => panic!("{error}"),
    };
    let names = response.headers_names();
    let headers = (names.iter())
        .map(|name| {
            (
                name.to_lowercase(),
                response.header(name).unwrap().to_owned(),
            )
        })
        .collect();
    let status = response.status();
    let mut body = Vec::new();
    response.into_reader().read_to_end(&mut body).unwrap();
    Told {
        status,
        headers,
        body,
    }
}
pub(super) fn hex(path: &str) -> String {
    path.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// a text longer than what a file is told by, each line saying where it is
pub(super) fn long() -> Vec<u8> {
    (0..30_000)
        .flat_map(|line| format!("line {line:>6}\n").into_bytes())
        .collect()
}

/// A repository pushed with one file of each kind; the id of its commit.
fn pushed(f: &Fixture, server: &Running, work: &std::path::Path) -> String {
    ok(work, &f.token, &["init", "-q", "--initial-branch=main"]);
    identity(work, &f.token);
    std::fs::create_dir(work.join("docs")).unwrap();
    let long = long();
    let files: [(&str, &[u8]); 11] = [
        ("long.txt", &long),
        ("docs/logo.png", PNG),
        ("photo.jpg", b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01"),
        ("moving.gif", b"GIF89a\x01\0\x01\0\0\0\0"),
        ("still.webp", b"RIFF\x1a\0\0\0WEBPVP8 \x0e\0\0\0"),
        ("drawn.svg", SVG),
        ("page.html", b"<!doctype html><script>alert(1)</script>\n"),
        ("notes.txt", "plain text\n\u{4e2d}\u{6587}\n".as_bytes()),
        ("latin.txt", b"caf\xe9\n"),
        ("data.bin", b"\0\x01\x02\x03"),
        ("a name; \"quoted\".txt", b"named\n"),
    ];
    for (name, bytes) in files {
        std::fs::write(work.join(name), bytes).unwrap();
    }
    std::os::unix::fs::symlink("notes.txt", work.join("link")).unwrap();
    ok(work, &f.token, &["add", "."]);
    let link = format!("160000,{ELSEWHERE},other");
    ok(
        work,
        &f.token,
        &["update-index", "--add", "--cacheinfo", &link],
    );
    ok(work, &f.token, &["commit", "-qm", "one of each"]);
    let url = format!("{}/git/repository", server.url);
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    text(ok(work, &f.token, &["rev-parse", "HEAD"]))
}

/// a service with that repository pushed, one account that reads it and one that does not
pub(super) struct Served {
    pub(super) f: Fixture,
    pub(super) server: Running,
    pub(super) work: alt_os::temp::TempDir,
    pub(super) commit: String,
    pub(super) reader: String,
    pub(super) stranger: String,
}
impl Served {
    pub(super) fn new() -> Self {
        let mut f = Fixture::new();
        user(&mut f, "reader", false);
        user(&mut f, "stranger", false);
        let (store, admin) = (&mut f.store, &f.credential);
        (store.set_grants(admin, "repository", "reader", true, false, &[])).unwrap();
        let server = start(&mut f);
        let (reader, _) = login(&server, "reader");
        let (stranger, _) = login(&server, "stranger");
        let work = alt_os::temp::tempdir().unwrap();
        let commit = pushed(&f, &server, work.path());
        Served {
            f,
            server,
            work,
            commit,
            reader,
            stranger,
        }
    }
    /// the file at `path` of the commit, asked for by the one who reads
    pub(super) fn at(&self, path: &str, with: &[(&str, &str)]) -> Told {
        let query = format!("commit={}&path={}", self.commit, hex(path));
        asked(&self.server, &query, Some(&self.reader), with)
    }
    pub(super) fn ask(&self, query: &str, with: &[(&str, &str)]) -> Told {
        asked(&self.server, query, Some(&self.reader), with)
    }
}
