//! What a branch, a tag or a commit has at a path is asked for in one request,
//! and a directory lists its files with their sizes.
use super::pages::{held_to_readers, hex, import, imported_commit, init, reading, write};
use super::*;
use crate::database::git::{ok, text};
use std::path::Path;

const LATIN: &[u8] = b"a/caf\xe9.txt";
const SPECIAL: &str = "a/sp ace&?#%+\u{e9}.txt";
/// a commit of another repository, which a link names
const ELSEWHERE: &str = "0123456789abcdef0123456789abcdef01234567";

/// A commit on `main` with a tag, one more on a branch, and one on a branch
/// that is pushed and deleted again: the three commits.
fn made(work: &Path, token: &str, url: &str) -> (String, String, String) {
    init(work, token);
    let head = || text(ok(work, token, &["rev-parse", "HEAD"]));
    let (latin, special) = (LATIN, SPECIAL.as_bytes());
    write(work, b"a/b/c.txt", b"twelve bytes");
    write(work, b"a/empty", b"");
    write(work, latin, b"latin\n");
    write(work, special, b"special\n");
    write(work, b"top.txt", b"top\n");
    std::os::unix::fs::symlink("b/c.txt", work.join("a/link")).unwrap();
    ok(work, token, &["add", "-A"]);
    let link = format!("160000,{ELSEWHERE},a/module");
    ok(
        work,
        token,
        &["update-index", "--add", "--cacheinfo", &link],
    );
    ok(work, token, &["commit", "-qm", "first"]);
    let first = head();
    ok(work, token, &["tag", "-am", "one", "v1"]);
    ok(work, token, &["checkout", "-qb", "feature/x"]);
    write(work, b"a/b/c.txt", b"on the branch");
    ok(work, token, &["commit", "-qam", "branch"]);
    let branch = head();
    ok(work, token, &["checkout", "-qb", "gone", &first]);
    write(work, b"gone.txt", b"gone\n");
    ok(work, token, &["add", "-A"]);
    ok(work, token, &["commit", "-qm", "gone"]);
    let gone = head();
    ok(
        work,
        token,
        &["push", "-q", url, "main", "feature/x", "gone", "v1"],
    );
    ok(work, token, &["push", "-q", url, ":gone"]);
    (first, branch, gone)
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn what_a_ref_has_at_a_path_is_a_directory_with_its_sizes_or_a_file() {
    let mut f = Fixture::new();
    let (server, reader, outsider) = reading(&mut f);
    let entry = |name: &str, path: &[u8], more: &str| {
        let asked = format!(
            "/web/repositories/repository/source?ref={name}&path={}{more}",
            hex(path)
        );
        get(&server, &asked, &reader)
    };
    // a repository nothing was pushed to has no branch to ask about
    assert_eq!(entry("", b"", "").0, 409);
    assert_eq!(entry("main", b"", "").0, 409);

    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    let (first, branch, gone) = made(work, &f.token, &url);
    let (latin, special, elsewhere) = (LATIN, SPECIAL.as_bytes(), ELSEWHERE);

    // a directory, by a branch: its entries as the page of a directory has
    // them, each file with its size
    let (status, page) = entry("main", b"a", "");
    assert_eq!(status, 200, "{page}");
    assert_eq!(
        (&page["commit"], &page["reference"]),
        (&json!(first), &json!("refs/heads/main"))
    );
    assert_eq!(
        (&page["kind"], &page["mode"], &page["bytes"]),
        (&json!("tree"), &json!(0o040000), &Value::Null)
    );
    assert_eq!(
        (&page["path"], &page["display_path"], &page["parent"]),
        (&json!(hex(b"a")), &json!("a"), &json!(""))
    );
    assert_eq!(
        (&page["next"], &page["object_url"]),
        (&Value::Null, &Value::Null)
    );
    let listed: Vec<(&str, &str, Option<u64>)> = (page["entries"].as_array().unwrap().iter())
        .map(|e| {
            (
                e["name"].as_str().unwrap(),
                e["kind"].as_str().unwrap(),
                e["bytes"].as_u64(),
            )
        })
        .collect();
    let expected = [
        ("b", "tree", None),
        ("caf\\xe9.txt", "blob", Some(6)),
        ("empty", "blob", Some(0)),
        ("link", "symlink", Some(7)),
        ("module", "gitlink", None),
        ("sp ace&?#%+\u{e9}.txt", "blob", Some(8)),
    ];
    assert_eq!(listed, expected);
    // the page of the directory by its commit is the same entries, sizes and all
    let tree = format!(
        "/web/repositories/repository/tree?commit={first}&path={}",
        hex(b"a")
    );
    let (status, by_commit) = get(&server, &tree, &reader);
    assert_eq!(status, 200, "{by_commit}");
    assert_eq!(by_commit["entries"], page["entries"]);
    // every size is the one Git says
    for listed in page["entries"].as_array().unwrap() {
        if let Some(bytes) = listed["bytes"].as_u64() {
            let oid = listed["oid"].as_str().unwrap();
            assert_eq!(
                text(ok(work, &f.token, &["cat-file", "-s", oid])),
                bytes.to_string()
            );
        }
    }
    // the tree of the commit, by nothing but the default branch
    let (status, root) = entry("", b"", "");
    assert_eq!(status, 200, "{root}");
    assert_eq!(
        (&root["reference"], &root["parent"], &root["path"]),
        (&json!("refs/heads/main"), &Value::Null, &json!(""))
    );
    assert_eq!(root["entries"][1]["name"], "top.txt");

    // a file: what it is, and where its content is asked for
    let content = |page: &Value| {
        let (status, object) = get(&server, page["object_url"].as_str().unwrap(), &reader);
        assert_eq!(status, 200, "{object}");
        object["text"].as_str().unwrap().to_owned()
    };
    for (name, commit, reference, text) in [
        ("main", &first, json!("refs/heads/main"), "twelve bytes"),
        (
            "refs/heads/main",
            &first,
            json!("refs/heads/main"),
            "twelve bytes",
        ),
        (
            "feature/x",
            &branch,
            json!("refs/heads/feature/x"),
            "on the branch",
        ),
        ("v1", &first, json!("refs/tags/v1"), "twelve bytes"),
        (
            "refs/tags/v1",
            &first,
            json!("refs/tags/v1"),
            "twelve bytes",
        ),
        (first.as_str(), &first, Value::Null, "twelve bytes"),
        (branch.as_str(), &branch, Value::Null, "on the branch"),
    ] {
        let (status, page) = entry(name, b"a/b/c.txt", "");
        assert_eq!(status, 200, "{name}: {page}");
        assert_eq!(
            (&page["commit"], &page["reference"]),
            (&json!(commit), &reference),
            "{name}"
        );
        assert_eq!(
            (&page["kind"], &page["mode"]),
            (&json!("blob"), &json!(0o100644))
        );
        assert_eq!(
            (&page["bytes"], &page["entries"]),
            (&json!(text.len()), &Value::Null)
        );
        assert_eq!(page["parent"], hex(b"a/b").as_str());
        assert_eq!(content(&page), text, "{name}");
    }
    // names that are no text and names an address has to escape; an empty file
    let (status, page) = entry("main", latin, "");
    assert_eq!(
        (status, &page["display_path"]),
        (200, &json!("a/caf\\xe9.txt"))
    );
    assert_eq!(content(&page), "latin\n");
    let (status, page) = entry("main", special, "");
    assert_eq!((status, &page["bytes"]), (200, &json!(8)));
    assert_eq!(content(&page), "special\n");
    assert_eq!(entry("main", b"a/empty", "").1["bytes"], 0);
    // a link in the tree is a file of where it leads; a link to another
    // repository is told with the commit it names, and nothing of it is here
    let (_, linked) = entry("main", b"a/link", "");
    assert_eq!(
        (&linked["kind"], &linked["mode"]),
        (&json!("symlink"), &json!(0o120000))
    );
    assert_eq!(content(&linked), "b/c.txt");
    let (status, module) = entry("main", b"a/module", "");
    assert_eq!(status, 200, "{module}");
    assert_eq!(
        (&module["kind"], &module["oid"]),
        (&json!("gitlink"), &json!(elsewhere))
    );
    assert_eq!(
        (&module["bytes"], &module["object_url"]),
        (&Value::Null, &Value::Null)
    );

    // what is not there
    for (name, path) in [
        ("main", &b"a/absent"[..]),
        ("main", b"a/b/c.txt/under"),
        ("main", b"a/module/under"),
        ("absent", b"a"),
        ("refs/heads/absent", b"a"),
        ("gone", b"a"),
        ("heads/main", b"a"),
    ] {
        assert_eq!(entry(name, path, "").0, 409, "{name}");
    }
    assert_eq!(entry("main", b"a/b/c.txt", "&after=1").0, 409);
    assert_eq!(entry("main", b"a", "&after=7").0, 409);
    assert_eq!(entry("main", b"a", "&after=6").1["entries"], json!([]));
    let bad = "/web/repositories/repository/source?ref=main&path=zz";
    assert_eq!(get(&server, bad, &reader).0, 409);
    // a commit no ref leads to, and one that never was
    assert_eq!(entry(&gone, b"a", "").0, 403);
    assert_eq!(entry(elsewhere, b"", "").0, 403);
    let asked = format!(
        "/web/repositories/repository/source?ref=main&path={}",
        hex(b"a")
    );
    held_to_readers(&server, &asked, &outsider);
}

/// A file of a name of five thousand bytes, which no request asks for by its
/// path: every page leaves it out and says that it left something out.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by browser acceptance and closing gate"]
fn an_entry_of_a_path_longer_than_is_told_is_left_out_of_every_page() {
    let mut f = Fixture::new();
    let (server, reader, _) = reading(&mut f);
    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    let url = format!("{}/git/repository", server.url);
    init(work, &f.token);
    let long = format!("under/{}", "n".repeat(5000));
    let files = [
        (long.as_str(), "long"),
        ("under/short", "short"),
        ("top", "top"),
    ];
    import(
        work,
        imported_commit(1, "importer@example.test", 1_700_000_001, &files).as_bytes(),
    );
    ok(work, &f.token, &["push", "-q", &url, "main"]);
    let commit = text(ok(work, &f.token, &["rev-parse", "main"]));
    let base = "/web/repositories/repository";
    let under = hex(b"under");
    let names = |page: &Value| -> Vec<String> {
        (page["entries"].as_array().unwrap().iter())
            .map(|entry| entry["name"].as_str().unwrap().to_owned())
            .collect()
    };
    for (asked, left_out) in [
        (format!("{base}/tree?commit={commit}&path={under}"), true),
        (format!("{base}/source?ref=main&path={under}"), true),
        (
            format!("{base}/tree/commits?commit={commit}&path={under}"),
            true,
        ),
        (format!("{base}/tree?commit={commit}"), false),
        (format!("{base}/tree/commits?commit={commit}"), false),
    ] {
        let (status, page) = get(&server, &asked, &reader);
        assert_eq!(status, 200, "{asked}: {page}");
        assert_eq!(page["entries_truncated"], left_out, "{asked}");
        let told = if left_out {
            vec!["short"]
        } else {
            vec!["top", "under"]
        };
        assert_eq!(names(&page), told, "{asked}");
        assert!(alt_json::to_vec(&page).unwrap().len() < 4096, "{asked}");
    }
    // the page of what the commit changed leaves it out the same way
    let (status, page) = get(
        &server,
        &format!("{base}/commits/{commit}/changes"),
        &reader,
    );
    assert_eq!(status, 200, "{page}");
    assert_eq!(
        (&page["files"], &page["files_truncated"]),
        (&json!(2), &json!(true))
    );
    // what a search goes on from names no entry that is left out
    let more = format!("{base}/tree/commits?commit={commit}&path={under}&more={commit}:0-1");
    assert_eq!(get(&server, &more, &reader).0, 409);
}
