//! The bytes of a file are given to a browser as what they are and as
//! nothing a browser would run, to whoever is shown the file and to no other.
use crate::database::git::{ok, text};
mod served;
use served::{ELSEWHERE, Served, asked, hex};

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn the_bytes_of_a_file_are_given_as_what_they_are_and_as_nothing_that_runs() {
    let served = Served::new();
    let (plain, kept) = ("text/plain; charset=utf-8", "application/octet-stream");
    for (path, kind, held) in [
        (
            "docs/logo.png",
            "image/png",
            "inline; filename*=UTF-8''logo.png",
        ),
        (
            "photo.jpg",
            "image/jpeg",
            "inline; filename*=UTF-8''photo.jpg",
        ),
        (
            "moving.gif",
            "image/gif",
            "inline; filename*=UTF-8''moving.gif",
        ),
        (
            "still.webp",
            "image/webp",
            "inline; filename*=UTF-8''still.webp",
        ),
        // what a browser would run or lay out is text
        ("drawn.svg", plain, "inline; filename*=UTF-8''drawn.svg"),
        ("page.html", plain, "inline; filename*=UTF-8''page.html"),
        ("notes.txt", plain, "inline; filename*=UTF-8''notes.txt"),
        ("latin.txt", kept, "attachment; filename*=UTF-8''latin.txt"),
        ("data.bin", kept, "attachment; filename*=UTF-8''data.bin"),
        (
            "a name; \"quoted\".txt",
            plain,
            "inline; filename*=UTF-8''a%20name%3B%20%22quoted%22.txt",
        ),
    ] {
        let told = served.at(path, &[]);
        assert_eq!(told.status, 200, "{path}");
        assert_eq!(told.header("content-type"), kind, "{path}");
        assert_eq!(told.header("content-disposition"), held, "{path}");
        assert_eq!(told.header("x-content-type-options"), "nosniff", "{path}");
        let policy = told.header("content-security-policy");
        assert_eq!(policy, "sandbox; default-src 'none'", "{path}");
        assert_eq!(told.header("accept-ranges"), "bytes", "{path}");
        let kept = told.header("cache-control");
        assert_eq!(kept, "private, no-cache", "{path}");
        let named = format!("HEAD:{path}");
        let blob = ok(served.work.path(), &served.f.token, &["rev-parse", &named]);
        assert_eq!(told.header("etag"), format!("\"{}\"", text(blob)));
        assert_eq!(
            told.body,
            std::fs::read(served.work.path().join(path)).unwrap()
        );
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn what_is_no_file_or_no_path_has_no_bytes_given() {
    let served = Served::new();
    // a directory, a link, a commit of another repository, a path with
    // nothing at it, and the tree itself
    for path in ["docs", "link", "other", "absent", "docs/logo.png/x", ""] {
        assert_eq!(served.at(path, &[]).status, 409, "{path}");
    }
    // a path is the names of entries and nothing else
    for path in [
        "../notes.txt",
        "docs/../notes.txt",
        "/notes.txt",
        "docs//logo.png",
        "./notes.txt",
        "docs/",
    ] {
        assert_eq!(served.at(path, &[]).status, 409, "{path}");
    }
    let unwritten = format!("commit={}&path=notes.txt", served.commit);
    assert_eq!(served.ask(&unwritten, &[]).status, 409);
    assert_eq!(served.at("notes.txt", &[]).status, 200);
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_file_is_asked_for_by_a_ref_or_by_a_commit_and_asked_of_again_each_time_it_is_shown() {
    let served = Served::new();
    let (commit, notes) = (&served.commit, hex("notes.txt"));
    // who reads a commit may change as what a ref names does: neither is
    // shown again without the service being asked
    let fixed = served.ask(&format!("commit={commit}&path={notes}"), &[]);
    let moving = served.ask(&format!("ref=main&path={notes}"), &[]);
    assert_eq!((fixed.status, moving.status), (200, 200));
    assert_eq!(moving.header("cache-control"), "private, no-cache");
    assert_eq!(fixed.header("cache-control"), "private, no-cache");
    assert_eq!(fixed.body, moving.body);
    assert_eq!(moving.header("etag"), fixed.header("etag"));
    let whole = served.ask(&format!("ref=refs/heads/main&path={notes}"), &[]);
    assert_eq!((whole.status, &whole.body), (200, &fixed.body));
    for query in [
        format!("ref=main&commit={commit}&path={notes}"),
        format!("path={notes}"),
        format!("commit=main&path={notes}"),
        format!("ref=absent&path={notes}"),
        format!("commit={commit}&path={notes}&download=1"),
    ] {
        assert_eq!(served.ask(&query, &[]).status, 409, "{query}");
    }
    // a commit no ref leads to is shown to nobody
    let lost = served.ask(&format!("commit={ELSEWHERE}&path={notes}"), &[]);
    assert!(lost.status == 403 || lost.status == 409, "{}", lost.status);
    assert_eq!(lost.header("etag"), "");
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_file_is_given_in_part_and_not_again_to_one_who_has_it() {
    let served = Served::new();
    let whole = served.at("notes.txt", &[]);
    let (tag, whole) = (whole.header("etag").to_owned(), whole.body.clone());
    let at = |with: &[(&str, &str)]| served.at("notes.txt", with);
    // one who has the file is told so and sent none of it
    let same = at(&[("If-None-Match", &tag)]);
    assert_eq!((same.status, same.body.len()), (304, 0));
    assert_eq!(same.header("etag"), tag);
    // it is told how the file is kept as the answer with the file told it,
    // and nothing of a file that is not sent
    assert_eq!(same.header("cache-control"), "private, no-cache");
    assert_eq!(same.header("x-content-type-options"), "nosniff");
    let policy = same.header("content-security-policy");
    assert_eq!(policy, "sandbox; default-src 'none'");
    for unsent in ["content-type", "content-disposition", "content-range"] {
        assert_eq!(same.header(unsent), "", "{unsent}");
    }
    let weak = format!("W/{tag}");
    assert_eq!(at(&[("If-None-Match", &weak)]).status, 304);
    assert_eq!(at(&[("If-None-Match", "*")]).status, 304);
    let unmet = at(&[("If-Match", "\"another\"")]);
    assert_eq!((unmet.status, unmet.body.len()), (412, 0));
    assert_eq!(at(&[("If-Match", &tag)]).status, 200);
    assert_eq!(at(&[("If-None-Match", "\"another\"")]).status, 200);
    // a run of its bytes, and none past its end
    let part = at(&[("Range", "bytes=6-9")]);
    assert_eq!((part.status, &part.body[..]), (206, &whole[6..10]));
    let range = format!("bytes 6-9/{}", whole.len());
    assert_eq!(part.header("content-range"), range);
    assert_eq!(part.header("content-type"), "text/plain; charset=utf-8");
    let last = at(&[("Range", "bytes=-4")]);
    assert_eq!(last.status, 206);
    assert_eq!(last.body, whole[whole.len() - 4..]);
    let beyond = at(&[("Range", "bytes=1000-")]);
    assert_eq!((beyond.status, beyond.body.len()), (416, 0));
    let range = format!("bytes */{}", whole.len());
    assert_eq!(beyond.header("content-range"), range);
    // a part asked of another file than this is answered with all of this one
    let other = at(&[("Range", "bytes=6-9"), ("If-Range", "\"another\"")]);
    assert_eq!((other.status, other.body.len()), (200, whole.len()));
    let current = at(&[("Range", "bytes=6-9"), ("If-Range", &tag)]);
    assert_eq!(current.status, 206);
    // a weak tag and any tag name no file a part is given of
    for named in [weak.as_str(), "*"] {
        let all = at(&[("Range", "bytes=6-9"), ("If-Range", named)]);
        assert_eq!((all.status, all.body.len()), (200, whole.len()), "{named}");
    }
    // a range that is not written as one says nothing, wherever it begins
    for range in ["bytes=6-abc", "bytes=1000-abc", "bytes=9-6", "lines=1-2"] {
        let all = at(&[("Range", range)]);
        assert_eq!((all.status, all.body.len()), (200, whole.len()), "{range}");
        assert_eq!(all.header("content-range"), "", "{range}");
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_file_longer_than_its_beginning_is_sent_whole_and_in_any_part() {
    let served = Served::new();
    let long = served::long();
    let whole = served.at("long.txt", &[]);
    assert_eq!(whole.status, 200);
    assert_eq!(whole.header("content-length"), long.len().to_string());
    assert_eq!(whole.header("content-type"), "text/plain; charset=utf-8");
    assert!(whole.body == long);
    for (first, last) in [
        (0, 11),
        (65_530, 65_545),
        (200_000, 329_999),
        (329_988, 329_999),
    ] {
        let range = format!("bytes={first}-{last}");
        let part = served.at("long.txt", &[("Range", &range)]);
        assert_eq!(part.status, 206, "{range}");
        assert_eq!(
            part.header("content-length"),
            (last - first + 1).to_string()
        );
        assert!(part.body == long[first..=last], "{range}");
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn whoever_is_not_shown_a_repository_is_given_no_byte_of_its_files() {
    let served = Served::new();
    let notes = hex("notes.txt");
    let tag = served.at("notes.txt", &[]).header("etag").to_owned();
    let conditions: [&[(&str, &str)]; 3] = [
        &[],
        &[("If-None-Match", tag.as_str())],
        &[("Range", "bytes=0-1")],
    ];
    for query in [
        format!("commit={}&path={notes}", served.commit),
        format!("ref=main&path={notes}"),
    ] {
        assert_eq!(asked(&served.server, &query, None, &[]).status, 401);
        for with in conditions {
            let refused = asked(&served.server, &query, Some(&served.stranger), with);
            assert_eq!(refused.status, 403, "{query}");
            assert!(!refused.body.windows(5).any(|bytes| bytes == b"plain"));
            assert_eq!(refused.header("etag"), "");
        }
        // a credential of another kind is no session of a browser
        let token = format!("Bearer {}", served.f.token);
        let bearer = asked(&served.server, &query, None, &[("Authorization", &token)]);
        assert_eq!(bearer.status, 401);
    }
}
