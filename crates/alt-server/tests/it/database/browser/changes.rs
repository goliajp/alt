//! What a commit changed is told as Git tells it: the same files, the same
//! renames, the same counts of lines.
use super::pages::{held_to_readers, hex, init, reading, unhex, write};
use super::*;
use crate::database::git::{ok, text};
use std::path::Path;

/// what Git says changed between two commits, renames found: a letter, the
/// path, and of a renamed file where it was and how much of it stayed
type Status = Vec<(char, Vec<u8>, Option<(Vec<u8>, u64)>)>;
fn status(work: &Path, token: &str, range: &[&str]) -> Status {
    let args = [
        "diff-tree",
        "-r",
        "-M",
        "--root",
        "--no-commit-id",
        "--name-status",
        "-z",
    ];
    let raw = ok(work, token, &[&args[..], range].concat());
    let mut tokens = raw.split(|b| *b == 0).filter(|token| !token.is_empty());
    let mut all = Vec::new();
    while let Some(letter) = tokens.next() {
        let first = tokens.next().unwrap().to_vec();
        all.push(match letter[0] {
            b'R' => {
                let score = std::str::from_utf8(&letter[1..]).unwrap().parse().unwrap();
                (
                    char::from(b'R'),
                    tokens.next().unwrap().to_vec(),
                    Some((first, score)),
                )
            }
            other => (char::from(other), first, None),
        });
    }
    all.sort();
    all
}
/// by its path, the lines added to a file and removed from it
type Counts = Vec<(Vec<u8>, Option<(u64, u64)>)>;
/// the lines Git counts added and removed in each file, none for one that is no text
fn counts(work: &Path, token: &str, range: &[&str]) -> Counts {
    let args = [
        "diff-tree",
        "-r",
        "-M",
        "--root",
        "--no-commit-id",
        "--numstat",
        "-z",
    ];
    let raw = ok(work, token, &[&args[..], range].concat());
    let mut tokens = raw.split(|b| *b == 0);
    let mut all = Vec::new();
    while let Some(token) = tokens.next().filter(|token| !token.is_empty()) {
        let mut fields = token.splitn(3, |b| *b == b'\t');
        let mut number = || {
            std::str::from_utf8(fields.next().unwrap())
                .unwrap()
                .parse::<u64>()
                .ok()
        };
        let (added, removed) = (number(), number());
        let path = match fields.next().unwrap() {
            // of a renamed file the two paths follow
            [] => tokens.nth(1).unwrap().to_vec(),
            path => path.to_vec(),
        };
        all.push((path, added.zip(removed)));
    }
    all.sort();
    all
}
/// The hunks `git diff` writes for the paths `of` between two commits, each
/// as a page tells one: where it begins in either version and how many lines
/// of each it has, what it is part of, and its lines. Where a hunk has no
/// line of a version Git counts the line before it and a page the line after.
fn diffed(work: &Path, token: &str, of: &[&str]) -> Vec<Value> {
    let said = String::from_utf8(ok(work, token, &[&["diff", "-M", "-U3"], of].concat())).unwrap();
    let mut hunks: Vec<Value> = Vec::new();
    for line in said.lines().skip_while(|line| !line.starts_with("@@")) {
        if let Some(header) = line.strip_prefix("@@ -") {
            let (ranges, section) = header.split_once(" @@").unwrap();
            let range = |text: &str| -> (u64, u64) {
                let (start, lines) = text.split_once(',').unwrap_or((text, "1"));
                let (start, lines): (u64, u64) = (start.parse().unwrap(), lines.parse().unwrap());
                (start + u64::from(lines == 0), lines)
            };
            let (old, new) = ranges.split_once(" +").unwrap();
            let ((old_start, old_lines), (new_start, new_lines)) = (range(old), range(new));
            let section = section.strip_prefix(' ').map(str::to_owned);
            hunks.push(
                json!({"old_start":old_start,"old_lines":old_lines,"new_start":new_start,
                "new_lines":new_lines,"section":section,"lines":[]}),
            );
        } else if !line.starts_with('\\') {
            let lines = hunks.last_mut().unwrap()["lines"].as_array_mut().unwrap();
            lines.push(json!(line));
        }
    }
    hunks
}
/// the same of a page of changes
fn told(page: &Value) -> Status {
    let path = |value: &Value| unhex(value.as_str().unwrap());
    let mut all: Status = (page["changes"].as_array().unwrap().iter())
        .map(|change| {
            let letter = match change["kind"].as_str().unwrap() {
                "added" => 'A',
                "deleted" => 'D',
                "modified" => 'M',
                "renamed" => 'R',
                other => panic!("{other}"),
            };
            let previous = (!change["previous_path"].is_null()).then(|| {
                (
                    path(&change["previous_path"]),
                    change["similarity"].as_u64().unwrap(),
                )
            });
            (letter, path(&change["path"]), previous)
        })
        .collect();
    all.sort();
    all
}
fn change<'a>(page: &'a Value, path: &[u8]) -> &'a Value {
    let found = |change: &&Value| change["path"] == hex(path).as_str();
    let all = page["changes"].as_array().unwrap();
    all.iter()
        .find(found)
        .unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(path)))
}
const LATIN: &[u8] = b"caf\xe9.txt";
const SPECIAL: &str = "sp ace&?#%+\u{e9} \"q\".txt";
/// a commit of another repository, which a link names
const ELSEWHERE: &str = "0123456789abcdef0123456789abcdef01234567";

struct Made {
    first: String,
    second: String,
    side: String,
    merge: String,
    nothing: String,
    /// of a branch that was pushed and deleted again
    gone: String,
}

/// Two commits that between them add, delete, change, rename and change the
/// mode of files with names of every kind, a merge and a commit of nothing,
/// made in `work` and pushed.
fn made(work: &Path, token: &str, url: &str) -> Made {
    init(work, token);
    let numbered = |what: &str, lines: std::ops::Range<u32>| -> String {
        lines.map(|n| format!("{what} {n}\n")).collect()
    };
    let head = || text(ok(work, token, &["rev-parse", "HEAD"]));
    let commit = |message: &str| {
        ok(work, token, &["add", "-A"]);
        ok(work, token, &["commit", "-qm", message]);
        head()
    };
    let big = numbered("a long line of a large file", 0..40_000);
    assert!(big.len() > 1024 * 1024);
    let (latin, special) = (LATIN, SPECIAL.as_bytes());
    write(work, b"kept.txt", numbered("line", 1..31).as_bytes());
    write(
        work,
        b"moved/old name.txt",
        numbered("moved", 1..41).as_bytes(),
    );
    write(work, b"bin.dat", b"\0\x01\x02 first");
    write(work, b"mode.sh", b"#!/bin/sh\n");
    write(work, b"gone.txt", b"gone\n");
    // a file that becomes a directory, and a directory that becomes a file
    write(work, b"turned", b"a file\n");
    write(work, b"turned-too.txt", b"beside it\n");
    write(work, b"was-dir/inner.txt", b"inside\n");
    // a directory that a file of a longer name comes to stand before in the tree
    write(work, b"lib/inner.txt", b"in the library\n");
    write(work, b"big.txt", big.as_bytes());
    write(work, latin, b"latin\n");
    write(work, special, b"special\n");
    let first = commit("first");

    let kept = numbered("line", 1..31).replace("line 10\n", "line ten\n") + "no end";
    write(work, b"kept.txt", kept.as_bytes());
    ok(work, token, &["mv", "moved/old name.txt", "new name.txt"]);
    let moved = numbered("moved", 1..41).replace("moved 7\n", "moved seven\n");
    write(work, b"new name.txt", moved.as_bytes());
    write(work, b"bin.dat", b"\0\x01\x02 second, and longer");
    let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(work.join("mode.sh"), executable).unwrap();
    std::fs::remove_file(work.join("gone.txt")).unwrap();
    std::fs::remove_file(work.join("turned")).unwrap();
    write(work, b"turned/inner.txt", b"now inside\n");
    write(work, b"turned-too.txt", b"beside it still\n");
    std::fs::remove_dir_all(work.join("was-dir")).unwrap();
    write(work, b"was-dir", b"now a file\n");
    write(work, b"lib/inner.txt", b"in the library still\n");
    write(work, b"lib-old.c", b"sorted before the directory\n");
    write(work, b"added.txt", b"new\n");
    write(
        work,
        b"big.txt",
        big.replace("file 77\n", "file seventy-seven\n").as_bytes(),
    );
    write(work, latin, b"latin\nmore\n");
    write(work, special, b"special\nmore\n");
    std::os::unix::fs::symlink("kept.txt", work.join("link")).unwrap();
    let link = format!("160000,{ELSEWHERE},module");
    ok(work, token, &["add", "-A"]);
    ok(
        work,
        token,
        &["update-index", "--add", "--cacheinfo", &link],
    );
    ok(work, token, &["commit", "-qm", "second"]);
    let second = head();
    ok(work, token, &["checkout", "-qb", "side", &first]);
    write(work, b"side.txt", b"side\n");
    let side = commit("side");
    ok(work, token, &["checkout", "-q", "main"]);
    write(work, b"main.txt", b"main\n");
    commit("main");
    ok(
        work,
        token,
        &["merge", "-q", "--no-ff", "-m", "merge", "side"],
    );
    let merge = head();
    ok(
        work,
        token,
        &["commit", "-q", "--allow-empty", "-m", "nothing"],
    );
    let nothing = head();
    ok(work, token, &["checkout", "-qb", "gone"]);
    write(work, b"gone.txt", b"on a branch that is deleted\n");
    let gone = commit("gone");
    ok(work, token, &["push", "-q", url, "main", "gone"]);
    ok(work, token, &["push", "-q", url, ":gone"]);
    Made {
        first,
        second,
        side,
        merge,
        nothing,
        gone,
    }
}

/// The page of each commit tells the files Git tells, with the counts Git counts.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn the_changes_of_a_commit_are_the_files_and_the_lines_git_tells() {
    let mut f = Fixture::new();
    let (server, reader, outsider) = reading(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    let Made {
        first,
        second,
        side,
        merge,
        nothing,
        gone,
    } = made(work, &f.token, &url);
    let changes = |commit: &str, query: &str| {
        let path = format!("/web/repositories/repository/commits/{commit}/changes{query}");
        get(&server, &path, &reader)
    };
    // the first commit against nothing, the second against the first, the merge
    // against its first parent
    let against = |commit: &str, range: &[&str]| {
        let (status_code, page) = changes(commit, "");
        assert_eq!(status_code, 200, "{page}");
        assert_eq!(page["commit"], commit);
        assert_eq!(told(&page), status(work, &f.token, range), "{commit}");
        assert_eq!(page["files"], page["changes"].as_array().unwrap().len());
        assert_eq!(
            (&page["files_truncated"], &page["next"]),
            (&json!(false), &Value::Null)
        );
        assert_eq!(page["similar_renames"], true);
        for (path, counted) in counts(work, &f.token, range) {
            let change = change(&page, &path);
            // what Git counts no lines of is what is told to be no text
            assert_eq!(
                change["uncompared"] == "binary",
                counted.is_none(),
                "{change}"
            );
            if !change["uncompared"].is_null() {
                assert!(change["compared"].is_null(), "{change}");
                continue;
            }
            let compared = &change["compared"];
            let (added, removed) = counted.unwrap_or_default();
            assert_eq!(
                (&compared["additions"], &compared["deletions"]),
                (&json!(added), &json!(removed)),
                "{change}"
            );
        }
        page
    };
    let root = against(&first, &[&first]);
    assert_eq!(root["parent"], Value::Null);
    assert_eq!(root["files"], 12);
    assert_eq!(change(&root, b"big.txt")["uncompared"], "size");
    let page = against(&second, &[&first, &second]);
    assert_eq!(page["parent"], first.as_str());
    let merged = against(&merge, &[&format!("{merge}^1"), &merge]);
    assert_eq!(
        merged["parent"],
        text(ok(work, &f.token, &["rev-parse", &format!("{merge}^1")])).as_str()
    );
    assert_eq!(told(&merged), [('A', b"side.txt".to_vec(), None)]);
    let empty = against(&nothing, &[&merge, &nothing]);
    assert_eq!(
        (&empty["files"], &empty["changes"]),
        (&json!(0), &json!([]))
    );
    // what is not there, and who is not answered
    assert_eq!(
        changes(&second, &format!("?path={}", hex(b"side.txt"))).0,
        409
    );
    assert_eq!(changes(&second, "?path=zz").0, 409);
    assert_eq!(changes(&second, "?after=x").0, 409);
    assert_eq!(
        changes(
            &second,
            &format!("?after={}", page["files"].as_u64().unwrap() + 1)
        )
        .0,
        409
    );
    assert_eq!(changes(ELSEWHERE, "").0, 403);
    // what a branch that was deleted held is told to nobody who knows its id
    assert_eq!(changes(&gone, "").0, 403);
    assert_eq!(
        changes(&gone, &format!("?path={}", hex(b"gone.txt"))).0,
        403
    );
    assert_eq!(changes(&side[..39], "").0, 409);
    let path = format!("/web/repositories/repository/commits/{second}/changes");
    held_to_readers(&server, &path, &outsider);
    // a branch that was never pushed by itself is led to by the merge
    assert_eq!(changes(&side, "").0, 200);
}

/// What changed inside each file of a commit is told by the kind of file it is.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn what_changed_in_a_file_is_told_as_its_kind_has_it() {
    let mut f = Fixture::new();
    let (server, reader, _) = reading(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    let Made { first, second, .. } = made(work, &f.token, &url);
    let (latin, special, elsewhere) = (LATIN, SPECIAL.as_bytes(), ELSEWHERE);
    let changes = |commit: &str, query: &str| {
        let path = format!("/web/repositories/repository/commits/{commit}/changes{query}");
        get(&server, &path, &reader)
    };
    let (status_code, page) = changes(&second, "");
    assert_eq!(status_code, 200, "{page}");

    // a changed file of text: the hunks, with the lines they begin at
    let kept = change(&page, b"kept.txt");
    assert_eq!(
        (&kept["kind"], &kept["before_mode"], &kept["after_mode"]),
        (&json!("modified"), &json!(0o100644), &json!(0o100644))
    );
    let compared = &kept["compared"];
    assert_eq!(
        (
            &compared["before_unterminated"],
            &compared["after_unterminated"]
        ),
        (&json!(false), &json!(true))
    );
    assert_eq!(compared["hunks_next"], Value::Null);
    assert_eq!(
        compared["hunks"][0],
        json!({"old_start":7,"old_lines":7,"new_start":7,"new_lines":7,"section":"line 6",
            "lines":[" line 7"," line 8"," line 9","-line 10","+line ten"," line 11"," line 12"," line 13"]})
    );
    assert_eq!(
        compared["hunks"][1]["lines"],
        json!([" line 28", " line 29", " line 30", "+no end"])
    );
    assert_eq!(
        (
            &compared["hunks"][1]["old_start"],
            &compared["hunks"][1]["new_start"]
        ),
        (&json!(28), &json!(28))
    );
    let size = |commit: &str, path: &str| -> u64 {
        text(ok(
            work,
            &f.token,
            &["cat-file", "-s", &format!("{commit}:{path}")],
        ))
        .parse()
        .unwrap()
    };
    assert_eq!(
        (&kept["before_bytes"], &kept["after_bytes"]),
        (
            &json!(size(&first, "kept.txt")),
            &json!(size(&second, "kept.txt"))
        )
    );
    // the hunks of every kind of change of text are those `git diff` writes,
    // line for line and number for number
    for paths in [
        vec!["kept.txt"],
        vec!["added.txt"],
        vec!["gone.txt"],
        vec![SPECIAL],
        vec!["link"],
        vec!["moved/old name.txt", "new name.txt"],
    ] {
        let range = [&[first.as_str(), second.as_str(), "--"][..], &paths].concat();
        let change = change(&page, paths.last().unwrap().as_bytes());
        let hunks = diffed(work, &f.token, &range);
        assert!(!hunks.is_empty(), "{paths:?}");
        assert_eq!(change["compared"]["hunks"], json!(hunks), "{paths:?}");
    }
    // a renamed file, with where it was and what changed in it
    let renamed = change(&page, b"new name.txt");
    assert_eq!(
        (&renamed["kind"], &renamed["previous_display_path"]),
        (&json!("renamed"), &json!("moved/old name.txt"))
    );
    assert_eq!(renamed["compared"]["hunks"][0]["lines"][3], "-moved 7");
    // a file that is no text is told to be none, with the two sizes
    let binary = change(&page, b"bin.dat");
    assert_eq!(
        (&binary["uncompared"], &binary["compared"]),
        (&json!("binary"), &Value::Null)
    );
    assert_eq!(
        (&binary["before_bytes"], &binary["after_bytes"]),
        (&json!(9), &json!(22))
    );
    // a mode alone, a file past what is compared, a link in the tree, a link to another repository
    let mode = change(&page, b"mode.sh");
    assert_eq!(
        (
            &mode["before_mode"],
            &mode["after_mode"],
            &mode["uncompared"]
        ),
        (&json!(0o100644), &json!(0o100755), &json!("identical"))
    );
    assert_eq!(mode["before"], mode["after"]);
    let large = change(&page, b"big.txt");
    assert_eq!(
        (
            &large["uncompared"],
            &large["compared"],
            &large["after_bytes"]
        ),
        (
            &json!("size"),
            &Value::Null,
            &json!(size(&second, "big.txt"))
        )
    );
    let linked = change(&page, b"link");
    assert_eq!(
        (&linked["after_mode"], &linked["after_bytes"]),
        (&json!(0o120000), &json!(8))
    );
    assert_eq!(
        linked["compared"]["hunks"][0]["lines"],
        json!(["+kept.txt"])
    );
    let module = change(&page, b"module");
    assert_eq!(
        (
            &module["uncompared"],
            &module["after"],
            &module["after_bytes"]
        ),
        (&json!("link"), &json!(elsewhere), &Value::Null)
    );
    assert_eq!(change(&page, b"gone.txt")["after"], Value::Null);
    // names that are no text, and names an address has to escape
    assert_eq!(change(&page, latin)["display_path"], "caf\\xe9.txt");
    assert_eq!(
        change(&page, special)["display_path"],
        std::str::from_utf8(special).unwrap()
    );

    // one file by its path: the same as the page has it, for any name
    for path in [&b"kept.txt"[..], latin, special, b"new name.txt"] {
        let (status_code, one) = changes(&second, &format!("?path={}", hex(path)));
        assert_eq!(status_code, 200, "{one}");
        assert_eq!(one["changes"], json!([change(&page, path).clone()]));
        assert_eq!(
            (&one["files"], &one["next"]),
            (&page["files"], &Value::Null)
        );
    }
}
