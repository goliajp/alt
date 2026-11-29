//! The commit that last changed each entry of a directory is the one
//! `git log -1 -- <entry>` names.
use super::pages::{
    held_to_readers, hex, import, imported_commit, init, reading, reading_long, unhex, write,
};
use super::*;
use crate::database::git::{ok, text};
use std::path::Path;

/// what Git says last changed `path` below `commit`: the commit, what it says first, and when
fn logged(work: &Path, token: &str, commit: &str, path: &[u8]) -> (String, String, String) {
    let literal = format!(":(literal){}", std::str::from_utf8(path).unwrap());
    let args = [
        "log",
        "-1",
        "--format=%H%n%s%n%ct",
        commit,
        "--",
        literal.as_str(),
    ];
    let said = text(ok(work, token, &args));
    let mut lines = said.lines().map(str::to_owned);
    let mut next = || lines.next().unwrap_or_default();
    (next(), next(), next())
}

/// A history with a merge and a directory below the root: each entry of the
/// root and of the directory is last changed by the commit Git names.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn the_last_change_of_each_entry_is_the_commit_git_names() {
    let mut f = Fixture::new();
    let (server, reader, outsider) = reading(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let commit = |message: &str| {
        ok(work, &f.token, &["add", "-A"]);
        ok(work, &f.token, &["commit", "-qm", message]);
        text(ok(work, &f.token, &["rev-parse", "HEAD"]))
    };
    let special = "sub/sp ace&?#%+\u{e9}.txt";
    write(work, b"never.txt", b"never\n");
    write(work, b"sub/first.txt", b"first\n");
    write(work, b"sub/deep/inner.txt", b"inner\n");
    write(work, special.as_bytes(), b"special\n");
    write(work, b"sub/caf\xe9.txt", b"latin\n");
    write(work, b"twice.txt", b"1\n");
    let first = commit("first\n\nwith more below");
    write(work, b"twice.txt", b"2\n");
    commit("second");
    ok(work, &f.token, &["checkout", "-qb", "side"]);
    write(work, b"sub/deep/inner.txt", b"inner on the side\n");
    write(work, b"side.txt", b"side\n");
    commit("side");
    ok(work, &f.token, &["checkout", "-q", "main"]);
    write(work, b"sub/first.txt", b"first again\n");
    commit("main");
    ok(
        work,
        &f.token,
        &["merge", "-q", "--no-ff", "-m", "merge", "side"],
    );
    let merge = text(ok(work, &f.token, &["rev-parse", "HEAD"]));
    // put back as it was: last changed by the commit that put it back
    write(work, b"twice.txt", b"1\n");
    write(work, special.as_bytes(), b"special, changed\n");
    let last = commit("last");
    ok(work, &f.token, &["checkout", "-qb", "gone"]);
    write(work, b"gone.txt", b"gone\n");
    let gone = commit("gone");
    ok(work, &f.token, &["push", "-q", &url, "main", "gone"]);
    ok(work, &f.token, &["push", "-q", &url, ":gone"]);

    let changed = |commit: &str, path: &[u8], more: &str| {
        let asked = format!(
            "/web/repositories/repository/tree/commits?commit={commit}&path={}{more}",
            hex(path)
        );
        get(&server, &asked, &reader)
    };
    for (commit, directory, entries) in [
        (&last, &b""[..], 4),
        (&last, b"sub", 4),
        (&last, b"sub/deep", 1),
        (&merge, b"", 4),
        (&merge, b"sub", 4),
        (&first, b"", 3),
    ] {
        let (status, page) = changed(commit, directory, "");
        assert_eq!(status, 200, "{page}");
        assert_eq!(
            (&page["pending"], &page["more"], &page["next"]),
            (&json!(0), &Value::Null, &Value::Null)
        );
        assert_eq!(
            (&page["commit"], &page["path"]),
            (&json!(commit), &json!(hex(directory)))
        );
        let found = page["entries"].as_array().unwrap();
        assert_eq!(found.len(), entries, "{page}");
        for entry in found {
            let path = unhex(entry["path"].as_str().unwrap());
            // a name that is no text was committed once, by the first commit
            if std::str::from_utf8(&path).is_err() {
                assert_eq!(
                    (&entry["name"], &entry["commit"]),
                    (&json!("caf\\xe9.txt"), &json!(first))
                );
                continue;
            }
            let (by, summary, at) = logged(work, &f.token, commit, &path);
            let told = (&entry["commit"], &entry["summary"], &entry["at"]);
            assert_eq!(
                told,
                (&json!(by), &json!(summary), &json!(at)),
                "{}",
                String::from_utf8_lossy(&path)
            );
        }
    }
    // the first line of what a commit says, and no more of it
    let (_, root) = changed(&last, b"", "");
    let never =
        (root["entries"].as_array().unwrap().iter()).find(|entry| entry["name"] == "never.txt");
    assert_eq!(never.unwrap()["summary"], "first");
    assert_eq!(never.unwrap()["commit"], first.as_str());

    // what is not there, and who is not answered
    assert_eq!(changed(&last, b"never.txt", "").0, 409);
    assert_eq!(changed(&last, b"absent", "").0, 409);
    assert_eq!(changed(&last, b"", "&after=5").0, 409);
    assert_eq!(changed(&last, b"", "&after=4").1["entries"], json!([]));
    assert_eq!(changed(&gone, b"", "").0, 403);
    assert_eq!(changed(&"0".repeat(40), b"", "").0, 403);
    let asked = format!("/web/repositories/repository/tree/commits?commit={last}");
    held_to_readers(&server, &asked, &outsider);
    // what a search goes on from is held to what the answer could have said:
    // commits a ref leads to, at which the entries are as they are asked about
    let more =
        |commit: &str, entries: &str| changed(&last, b"", &format!("&more={commit}:{entries}")).0;
    assert_eq!(more(&last, "0-3"), 200);
    assert_eq!(more(&gone, "0"), 403);
    assert_eq!(more(&"0".repeat(40), "0"), 403);
    // the first commit has no `side.txt`
    assert_eq!(more(&first, "1"), 409);
    assert_eq!(more(&last, "4"), 409);
    assert_eq!(more(&last, "x"), 409);
}

/// Two thousand five hundred commits above the one that made a directory of
/// four hundred and fifty files: one answer goes through two thousand of them
/// and says what to ask again with, and the directory is asked for in windows.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn a_last_change_further_down_than_one_answer_goes_is_asked_for_again() {
    let mut f = Fixture::new();
    let (server, reader, _) = reading_long(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let wide: Vec<(String, String)> = (0..450)
        .map(|n| (format!("wide/f{n:03}"), format!("{n}")))
        .collect();
    let mut files: Vec<(&str, &str)> = wide
        .iter()
        .map(|(path, content)| (&**path, &**content))
        .collect();
    files.push(("old.txt", "old"));
    let mut stream = imported_commit(1, "importer@example.test", 1_700_000_001, &files);
    for mark in 2..=2501 {
        let content = mark.to_string();
        let at = 1_700_000_000 + mark as u64;
        stream += &imported_commit(mark, "importer@example.test", at, &[("tick.txt", &content)]);
    }
    import(work, stream.as_bytes());
    let rev = |name: &str| text(ok(work, &f.token, &["rev-parse", name]));
    let (tip, root) = (rev("main"), rev("main~2500"));
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    let changed = |query: &str| {
        let asked = format!("/web/repositories/repository/tree/commits?commit={tip}{query}");
        let (status, page) = get(&server, &asked, &reader);
        assert_eq!(status, 200, "{page}");
        page
    };
    let names = |page: &Value| -> Vec<(String, String)> {
        (page["entries"].as_array().unwrap().iter())
            .map(|e| {
                (
                    e["name"].as_str().unwrap().to_owned(),
                    e["commit"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };

    // what the tip changed is found at once; the rest is two thousand commits further down
    let first = changed("");
    assert_eq!(names(&first), [("tick.txt".to_owned(), tip.clone())]);
    assert_eq!(
        (&first["pending"], &first["next"]),
        (&json!(2), &Value::Null)
    );
    let more = first["more"].as_str().unwrap();
    assert_eq!(more, format!("{}:0.2", rev("main~2000")));
    let second = changed(&format!("&more={more}"));
    assert_eq!(
        names(&second),
        [
            ("old.txt".to_owned(), root.clone()),
            ("wide".to_owned(), root.clone())
        ]
    );
    assert_eq!(
        (&second["pending"], &second["more"]),
        (&json!(0), &Value::Null)
    );
    assert_eq!(second["entries"][0]["at"], "1700000001");

    // the directory of four hundred and fifty files, two hundred to a window
    let wide = format!("&path={}", hex(b"wide"));
    let (mut after, mut found) = (0, Vec::new());
    loop {
        let begun = changed(&format!("{wide}&after={after}"));
        assert_eq!(begun["entries"], json!([]));
        let rest = changed(&format!(
            "{wide}&after={after}&more={}",
            begun["more"].as_str().unwrap()
        ));
        assert_eq!((&rest["pending"], &rest["more"]), (&json!(0), &Value::Null));
        assert_eq!(rest["next"], begun["next"]);
        found.extend(names(&rest));
        match rest["next"].as_str() {
            Some(next) => after = next.parse().unwrap(),
            None => break,
        }
    }
    let all: Vec<(String, String)> = (0..450)
        .map(|n| (format!("f{n:03}"), root.clone()))
        .collect();
    assert_eq!(found, all);
    assert_eq!(after, 400);
}
