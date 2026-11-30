//! The history of a path is the commits `git log --first-parent -- <path>`
//! names, and the history of an author goes by what a page shows of a commit.
use super::pages::{held_to_readers, hex, import, imported_commit, init, reading_long, write};
use super::settings::served;
use super::*;
use crate::database::git::{ok, text};
use std::path::Path;

fn oids(page: &Value) -> Vec<String> {
    (page["items"].as_array().unwrap().iter())
        .map(|item| item["oid"].as_str().unwrap().to_owned())
        .collect()
}
/// the commits of the first-parent history of `main` that Git says changed `path`
fn logged(work: &Path, token: &str, path: &str) -> Vec<String> {
    let args = ["log", "--first-parent", "--format=%H", "main", "--", path];
    text(ok(work, token, &args))
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_history_is_asked_for_by_a_path_and_by_who_a_page_shows_as_the_author() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    user(&mut f, "outsider", false);
    for reader in ["alice", "mallory"] {
        (f.store)
            .set_grants(&f.credential, "repository", reader, true, false, &[])
            .unwrap();
    }
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let commit = |file: &str, content: &str, email: &str| {
        write(work, file.as_bytes(), content.as_bytes());
        ok(work, &f.token, &["add", "-A"]);
        let author = format!("--author=As Written <{email}>");
        ok(work, &f.token, &["commit", "-qm", file, &author]);
        text(ok(work, &f.token, &["rev-parse", "HEAD"]))
    };
    let (hers, stranger) = ("Private@Example.com", "stranger@example.com");
    let special = "sub/sp ace&?#%+\u{e9}.txt";
    let first = commit("a.txt", "1\n", hers);
    let second = commit("b.txt", "1\n", stranger);
    ok(work, &f.token, &["checkout", "-qb", "side"]);
    let side = commit("a.txt", "on the side\n", stranger);
    ok(work, &f.token, &["checkout", "-q", "main"]);
    let third = commit("sub/c.txt", "1\n", hers);
    ok(
        work,
        &f.token,
        &["merge", "-q", "--no-ff", "-m", "merge", "side"],
    );
    let merge = text(ok(work, &f.token, &["rev-parse", "HEAD"]));
    let fourth = commit(special, "1\n", stranger);
    write(work, b"sub/c.txt", b"2\n");
    let fifth = commit("a.txt", "last\n", stranger);
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    let (alice, mallory) = (login(&server, "alice"), login(&server, "mallory"));
    let history = |query: &str, cookie: &str| {
        let path = format!("/web/repositories/repository/commits{query}");
        get(&server, &path, cookie)
    };
    let sought = |query: &str| {
        let (status, page) = history(query, &mallory.0);
        assert_eq!(status, 200, "{query}: {page}");
        assert_eq!(page["next"], Value::Null, "{query}");
        oids(&page)
    };

    // by a path: a file, a directory, a name an address has to escape, what was never there
    for path in [
        "a.txt",
        "b.txt",
        "sub",
        "sub/c.txt",
        special,
        "absent.txt",
        "a.txt/under",
    ] {
        let by_path = sought(&format!("?path={}", hex(path.as_bytes())));
        assert_eq!(by_path, logged(work, &f.token, path), "{path}");
    }
    // the merge changed the file from what its first parent has, and the
    // commit of the side is not of the first-parent history
    let by_path = sought(&format!("?path={}", hex(b"a.txt")));
    assert_eq!(by_path, [fifth.as_str(), merge.as_str(), first.as_str()]);
    assert!(!sought("").contains(&side));
    assert_eq!(
        sought(&format!("?path={}", hex(b"sub"))),
        [fifth.as_str(), fourth.as_str(), third.as_str()]
    );
    // from a commit on
    let from = format!("?after={third}&path={}", hex(b"a.txt"));
    assert_eq!(sought(&from), [first.as_str()]);

    // By an author: her account by its id and by its login name, and the
    // address it shows. The address she does not show finds nothing, for her
    // as for anyone: what a page does not show of an author is not asked by.
    let id = alice.1["user"]["id"].as_str().unwrap();
    for author in [id, "alice", "shown@example.com", "Shown@Example.COM"] {
        assert_eq!(
            sought(&format!("?author={author}")),
            [third.as_str(), first.as_str()],
            "{author}"
        );
    }
    for cookie in [&mallory.0, &alice.0] {
        for author in [
            "private@example.com",
            "Private@Example.com",
            "As Written",
            "nobody",
        ] {
            let (status, page) = history(&format!("?author={}", author.replace(' ', "+")), cookie);
            assert_eq!(
                (status, &page["items"], &page["next"]),
                (200, &json!([]), &Value::Null),
                "{author}"
            );
        }
    }
    // whoever is no account is found by the address the object has
    assert_eq!(
        sought("?author=stranger@example.com"),
        [fifth.as_str(), fourth.as_str(), second.as_str()]
    );
    // by both
    let both = format!("?author=alice&path={}", hex(b"a.txt"));
    assert_eq!(sought(&both), [first.as_str()]);
    let both = format!(
        "?author=stranger@example.com&path={}&after={fourth}",
        hex(b"sub")
    );
    assert_eq!(sought(&both), [fourth.as_str()]);
    // the commits found are shown as the page of history shows them
    let (_, plain) = history("", &mallory.0);
    let (_, found) = history("?author=alice", &mallory.0);
    let third_plain =
        (plain["items"].as_array().unwrap().iter()).find(|item| item["oid"] == third.as_str());
    assert_eq!(Some(&found["items"][0]), third_plain);

    // what is refused, and who is not answered
    let outsider = login(&server, "outsider").0;
    for query in ["?path=zz", "?path=2f", "?after=x"] {
        assert_eq!(history(query, &mallory.0).0, 409, "{query}");
    }
    assert_eq!(
        history(&format!("?author={}", "a".repeat(321)), &mallory.0).0,
        409
    );
    assert_eq!(
        history(
            &format!("?author=alice&after={}", "0".repeat(40)),
            &mallory.0
        )
        .0,
        403
    );
    assert_eq!(
        history(&format!("?author=alice&after={side}"), &mallory.0).0,
        200
    );
    let asked = format!(
        "/web/repositories/repository/commits?path={}",
        hex(b"a.txt")
    );
    held_to_readers(&server, &asked, &outsider);
}

/// A history of two thousand one hundred commits: one answer goes through two
/// thousand of them, and reads four hundred to ask whose they are. A page that
/// did not fill says where the next begins, and the pages together are what
/// Git names.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_history_sought_further_than_one_answer_goes_is_asked_for_page_after_page() {
    let mut f = Fixture::new();
    let (server, reader, _) = reading_long(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let email = "importer@example.test";
    let mut stream = imported_commit(
        1,
        email,
        1_700_000_001,
        &[("rare.txt", "rare"), ("tick.txt", "1")],
    );
    for mark in 2..=2100 {
        let content = mark.to_string();
        let mut files = vec![("tick.txt", content.as_str())];
        if mark % 50 == 0 {
            files.push(("often.txt", content.as_str()));
        }
        stream += &imported_commit(mark, email, 1_700_000_000 + mark as u64, &files);
    }
    import(work, stream.as_bytes());
    let rev = |name: &str| text(ok(work, &f.token, &["rev-parse", name]));
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    let history = |query: &str| {
        let path = format!("/web/repositories/repository/commits{query}");
        let (status, page) = get(&server, &path, &reader);
        assert_eq!(status, 200, "{query}: {page}");
        page
    };
    // every page of what is sought, and how many pages there were
    let all = |query: &str| {
        let (mut found, mut pages, mut after) = (Vec::new(), 0, String::new());
        loop {
            let page = history(&format!("{query}{after}"));
            found.extend(oids(&page));
            pages += 1;
            match page["next"].as_str() {
                Some(next) => after = format!("&after={next}"),
                None => return (found, pages),
            }
        }
    };

    // how far below the tip a commit is
    let below = |commit: &str| -> usize {
        let counted = ok(
            work,
            &f.token,
            &["rev-list", "--count", &format!("{commit}..main")],
        );
        text(counted).parse().unwrap()
    };
    // the one commit of a file is past what the first answer goes through:
    // that page holds nothing and says where the next begins, which is as far
    // below the tip as the work of an answer takes it and no further
    let rare = format!("?path={}", hex(b"rare.txt"));
    let first = history(&rare);
    assert_eq!(first["items"], json!([]));
    let next = below(first["next"].as_str().unwrap());
    assert!((1000..2099).contains(&next), "{next} below");
    let (found, pages) = all(&rare);
    assert_eq!(found, [rev("main~2099")]);
    assert!((2..=3).contains(&pages), "{pages} pages");
    // forty commits to a page at the most, as the history of everything has
    let often = format!("?path={}", hex(b"often.txt"));
    let first = history(&often);
    assert!((20..=40).contains(&oids(&first).len()), "{first}");
    let (found, pages) = all(&often);
    assert_eq!(found, logged(work, &f.token, "often.txt"));
    assert_eq!(found.len(), 42);
    assert!((2..=3).contains(&pages), "{pages} pages");

    // by an author, of whom every commit is: forty to a page, each page from
    // where the last ended
    let by = format!("?author={email}");
    let first = history(&by);
    assert_eq!(
        oids(&first),
        text(ok(work, &f.token, &["log", "--format=%H", "-40", "main"]))
            .lines()
            .collect::<Vec<_>>()
    );
    assert_eq!(first["next"], rev("main~40").as_str());
    let second = history(&format!("{by}&after={}", rev("main~40")));
    assert_eq!(second["items"][0]["oid"], rev("main~40").as_str());
    // by an author of whom none is: a page of nothing after four hundred
    // commits were asked about, and the next from there
    let none = history("?author=absent@example.test");
    assert_eq!(
        (&none["items"], &none["next"]),
        (&json!([]), &json!(rev("main~400")))
    );
    let (found, pages) = all("?author=absent@example.test");
    assert_eq!((found.len(), pages), (0, 6));
}
