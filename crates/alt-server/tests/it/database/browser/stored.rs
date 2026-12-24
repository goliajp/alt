//! What the bounds of a page go by is told by the segments a push was stored
//! in, and the place of a page that takes work is held while it is made.
use super::pages::{hex, init, reading_long, write};
use super::*;
use crate::database::git::{ok, text};

/// three commits, each of a version of a file of nine megabytes that is no
/// text and of a small one
fn versions(work: &std::path::Path, token: &str) -> Vec<String> {
    let mut content = vec![0u8];
    let mut state = 1u32;
    while content.len() < 9 * 1024 * 1024 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        content.extend_from_slice(format!("{state:08x} of a file that is no text\n").as_bytes());
    }
    let mut commits = Vec::new();
    for version in 0..3 {
        content.extend_from_slice(format!("version {version}\n").as_bytes());
        write(work, b"huge.bin", &content);
        write(work, b"small.txt", format!("{version}\n").as_bytes());
        ok(work, token, &["add", "-A"]);
        ok(work, token, &["commit", "-qm", "version"]);
        commits.push(text(ok(work, token, &["rev-parse", "HEAD"])));
    }
    commits
}

/// Three versions of a file of nine megabytes that is no text, pushed at once:
/// Git stores two of them as deltas, and the index of the segment says which.
/// A version stored as a delta of that size is not restored to see what it
/// is, so the commit that changed one such into another tells its size alone;
/// where a version is stored whole its beginning tells that it is no text.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_large_file_stored_as_a_delta_is_told_by_its_size_and_one_stored_whole_by_its_beginning() {
    let mut f = Fixture::new();
    let (server, _, _) = reading_long(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let commits = versions(work, &f.token);
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    let reader = login(&server, "reader").0;

    // what the index of the segment says of each version
    let view = f.store.pack_view(&f.credential, "repository").unwrap();
    let stored = |commit: &str, path: &str| {
        let at = format!("{commit}:{path}");
        let oid = text(ok(work, &f.token, &["rev-parse", &at]));
        let (_, bytes, delta) = f.store.viewed_object(&view, oid.parse().unwrap()).unwrap();
        (bytes, delta)
    };
    let huge = commits.iter().map(|commit| stored(commit, "huge.bin"));
    let (sizes, deltas): (Vec<u64>, Vec<bool>) = huge.unzip();
    assert!(sizes.iter().all(|bytes| *bytes > 9 * 1024 * 1024));
    let as_deltas = deltas.iter().filter(|delta| **delta).count();
    assert_eq!(as_deltas, 2, "{deltas:?}");
    assert!(!stored(&commits[0], "small.txt").1);

    // the two commits that changed the file: one from a delta to a delta
    let mut told = Vec::new();
    for at in [1, 2] {
        let (commit, file) = (&commits[at], hex(b"huge.bin"));
        let path = format!("/web/repositories/repository/commits/{commit}/changes?path={file}");
        let (status, page) = get(&server, &path, &reader);
        assert_eq!(status, 200, "{page}");
        let change = &page["changes"][0];
        let both = deltas[at - 1] && deltas[at];
        let expected = if both { "size" } else { "binary" };
        assert_eq!(change["uncompared"], expected, "{deltas:?} {change}");
        assert!(change["compared"].is_null());
        told.push(expected);
    }
    assert!(told.contains(&"size"), "{told:?}");
}

/// Two commits of two files of ten thousand short lines, changed from top to
/// bottom between them, which takes a page a while to compare.
fn compared_long(work: &std::path::Path, token: &str) -> Vec<String> {
    let lines = |seed: u32| -> String {
        let mut state = seed.wrapping_mul(2_654_435_761) | 1;
        (0..10_000)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                format!("{}\n", char::from(b'a' + (state >> 24) as u8 % 26))
            })
            .collect()
    };
    let mut commits = Vec::new();
    for version in 0..2u32 {
        for file in 0..2u32 {
            let content = lines(version * 10 + file + 1);
            write(work, format!("f{file}").as_bytes(), content.as_bytes());
        }
        ok(work, token, &["add", "-A"]);
        ok(work, token, &["commit", "-qm", "lines"]);
        commits.push(text(ok(work, token, &["rev-parse", "HEAD"])));
    }
    commits
}

/// While a page that takes work is made for an account, another such page
/// of that account is told to come again in two seconds, and any other page
/// is answered: the service of this test has two places, of which one account
/// has one.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_page_that_takes_work_has_its_place_while_it_is_made() {
    let mut f = Fixture::new();
    let (server, reader, _) = reading_long(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let commits = compared_long(work, &f.token);
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    let base = "/web/repositories/repository";
    let slow = format!("{base}/commits/{}/changes", commits[1]);
    let other = format!("{base}/commits?path={}", hex(b"f0"));
    let (made, refused) = std::thread::scope(|scope| {
        // refused itself where one of the others has the place first
        let making = scope.spawn(|| {
            let until = std::time::Instant::now() + Duration::from_secs(120);
            loop {
                let made = get(&server, &slow, &reader);
                if made.0 != 503 || std::time::Instant::now() >= until {
                    return made;
                }
            }
        });
        // asked again and again while the first is made, until one is refused
        let mut refused = None;
        while !making.is_finished() && refused.is_none() {
            std::thread::sleep(Duration::from_millis(20));
            let asked = send(&server, "GET", &other, Some(&reader), None, None, None);
            if asked.status() == 503 {
                // a page that takes no work is answered meanwhile
                let tree = format!("{base}/tree?commit={}", commits[1]);
                assert_eq!(get(&server, &tree, &reader).0, 200);
                refused = Some(asked.header("Retry-After").map(str::to_owned));
            }
        }
        (making.join().unwrap(), refused)
    });
    assert_eq!(made.0, 200, "{}", made.1);
    assert_eq!(made.1["changes"].as_array().unwrap().len(), 2);
    assert_eq!(refused, Some(Some("2".to_owned())));
    // once it is made the place is free again
    assert_eq!(get(&server, &other, &reader).0, 200);
}
