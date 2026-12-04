//! A commit whose line that says who signed it is one `git fsck` refuses is
//! refused where a push brings it, with what Git says of it, and kept where
//! the repository holds it already.

use super::super::fsck_anew::{commit, id, planted, tree};
use super::super::*;

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by server acceptance and closing gate"]
fn a_push_is_refused_for_a_signed_line_git_fsck_refuses_only_where_it_brings_the_commit() {
    use alt_pack_segment::Kind;
    let f = Fixture::new();
    let x = b"x\n".as_slice();
    let root = tree(&[("100644", b"f", id(ObjectKind::Blob, x))]);
    let root_id = id(ObjectKind::Tree, &root);
    // held from before: a committer line with two addresses
    let two = "A <first@example.test> <a@example.test> 1 +0000";
    let first = commit(root_id, None, "taken before");
    let first = String::from_utf8(first).unwrap();
    let first = first.replace(
        "committer A <a@example.test> 1 +0000",
        &format!("committer {two}"),
    );
    let first_id = id(ObjectKind::Commit, first.as_bytes());
    let objects = [
        (Kind::Blob, x),
        (Kind::Tree, &root[..]),
        (Kind::Commit, first.as_bytes()),
    ];
    planted(&f, &objects, first_id);
    let server = Running::start(&f);
    let temp = alt_os::temp::tempdir().unwrap();
    let url = format!("{}/git/repository", server.url);
    let token = f.token.clone();
    ok(
        temp.path(),
        &token,
        &["clone", "-q", "--bare", &url, "work"],
    );
    let work = temp.path().join("work");
    let work = work.as_path();
    let git = |args: &[&str]| text(ok(work, &token, args));
    identity(work, &token);
    let pushed = |parent: &str, name: &str, committer: &str, tagged: bool| {
        // a tag is of a commit signed as Git writes it
        let by = if tagged {
            "A <a@example.test> 3 +0000"
        } else {
            committer
        };
        let made = format!(
            "tree {root_id}\nparent {parent}\nauthor A <a@example.test> 1 +0000\ncommitter {by}\n\n{name}\n"
        );
        std::fs::write(work.join(name), made).unwrap();
        let mut made = git(&["hash-object", "-t", "commit", "--literally", "-w", name]);
        let mut to = "refs/heads/main".to_owned();
        if tagged {
            let tag = format!("object {made}\ntype commit\ntag t\ntagger {committer}\n\nt\n");
            std::fs::write(work.join("tag"), tag).unwrap();
            made = git(&["hash-object", "-t", "tag", "--literally", "-w", "tag"]);
            to = format!("refs/tags/{name}");
        }
        let pushing = super::super::git(work, &token, &["push", &url, &format!("{made}:{to}")]);
        let said = String::from_utf8_lossy(&pushing.stderr).into_owned();
        (made, pushing.status.success(), said)
    };
    // on top of what is held, a commit signed as Git writes it
    let (second, taken, said) = pushed(
        &first_id.to_string(),
        "fine",
        "A <a@example.test> 2 +0000",
        false,
    );
    assert!(taken, "{said}");
    for (name, committer, why) in [
        (
            "two",
            two,
            "badDate: invalid author/committer line - bad date",
        ),
        (
            "undated",
            "A <a@example.test>",
            "missingSpaceBeforeDate: invalid author/committer line - missing space before date",
        ),
        (
            "unspaced",
            "A<a@example.test> 2 +0000",
            "missingSpaceBeforeEmail: invalid author/committer line - missing space before email",
        ),
        (
            "twice",
            "A <a@example.test> 2 +0000\ncommitter B <b@example.test> 2 +0000",
            "multipleCommitters: invalid format - multiple 'committer' lines",
        ),
    ] {
        let (made, taken, said) = pushed(&second, name, committer, false);
        assert!(!taken, "{name}");
        let expected = format!("remote: error: object {made}: {why}");
        assert!(said.contains(&expected), "{said}");
    }
    // a tag is held to its tagger
    let (made, taken, said) = pushed(&second, "tagged", "A <a@example.test> 2 -0000", true);
    assert!(taken, "{said}");
    assert!(git(&["ls-remote", &url, "refs/tags/tagged"]).starts_with(&made));
    let (made, taken, said) = pushed(&second, "padded", "A <a@example.test> 02 +0000", true);
    assert!(!taken);
    let why = "zeroPaddedDate: invalid author/committer line - zero-padded date";
    assert!(
        said.contains(&format!("remote: error: object {made}: {why}")),
        "{said}"
    );
    let main = git(&["ls-remote", &url, "refs/heads/main"]);
    assert!(main.starts_with(&second), "{main}");

    // A pack that carries again what the repository holds, as Git's own
    // client does not send it: the commit held from before is in it beside a
    // new one, and the push is not refused for it.
    let next = format!(
        "tree {root_id}\nparent {second}\nauthor A <a@example.test> 1 +0000\ncommitter A <a@example.test> 4 +0000\n\nnext\n"
    );
    std::fs::write(work.join("next"), next).unwrap();
    let next = git(&["hash-object", "-t", "commit", "-w", "next"]);
    let mut packing = alt_testutil::git_command()
        .args(["pack-objects", "--stdout", "-q", "--revs"])
        .current_dir(work)
        .stdin(alt_os::process::Stdio::piped())
        .stdout(alt_os::process::Stdio::piped())
        .spawn()
        .unwrap();
    let whole = std::io::Write::write_all(
        &mut packing.stdin.take().unwrap(),
        format!("{next}\n").as_bytes(),
    );
    let pack = packing.wait_with_output().unwrap().stdout;
    whole.unwrap();
    let mut body = Vec::new();
    let command = format!("{second} {next} refs/heads/main\0report-status\n");
    alt_wire::pkt::write_data(&mut body, command.as_bytes()).unwrap();
    alt_wire::pkt::write_flush(&mut body).unwrap();
    body.extend_from_slice(&pack);
    let (status, report) = super::super::raw_push::receive(&url, &token, &body);
    assert_eq!(status, 200, "{report}");
    assert!(report.contains("ok refs/heads/main"), "{report}");
    let main = git(&["ls-remote", &url, "refs/heads/main"]);
    assert!(main.starts_with(&next), "{main}");
}

/// A commit without its author or its committer where Git looks for it is
/// refused where a push brings it, with what `git fsck` says, and a commit
/// the repository holds without one is built upon.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by server acceptance and closing gate"]
fn a_push_is_refused_for_a_commit_without_a_line_git_requires_only_where_it_brings_it() {
    use alt_pack_segment::Kind;
    let f = Fixture::new();
    let x = b"x\n".as_slice();
    let root = tree(&[("100644", b"f", id(ObjectKind::Blob, x))]);
    let root_id = id(ObjectKind::Tree, &root);
    let signed = "A <a@example.test> 1 +0000";
    // held from before: a commit with no committer
    let first = format!("tree {root_id}\nauthor {signed}\n\ntaken before\n");
    let first_id = id(ObjectKind::Commit, first.as_bytes());
    let objects = [
        (Kind::Blob, x),
        (Kind::Tree, &root[..]),
        (Kind::Commit, first.as_bytes()),
    ];
    planted(&f, &objects, first_id);
    let server = Running::start(&f);
    let temp = alt_os::temp::tempdir().unwrap();
    let url = format!("{}/git/repository", server.url);
    let token = f.token.clone();
    let cloning = ["clone", "-q", "--bare", &url, "work"];
    ok(temp.path(), &token, &cloning);
    let work = temp.path().join("work");
    let work = work.as_path();
    let git = |args: &[&str]| text(ok(work, &token, args));
    let pushed = |name: &str, lines: &str| {
        let made = format!("tree {root_id}\nparent {first_id}\n{lines}\n{name}\n");
        std::fs::write(work.join(name), made).unwrap();
        let made = git(&["hash-object", "-t", "commit", "--literally", "-w", name]);
        let to = format!("{made}:refs/heads/main");
        let pushing = super::super::git(work, &token, &["push", &url, &to]);
        let said = String::from_utf8_lossy(&pushing.stderr).into_owned();
        (made, pushing.status.success(), said)
    };
    let (author, committer) = (
        format!("author {signed}\n"),
        format!("committer {signed}\n"),
    );
    for (name, lines, why) in [
        (
            "unauthored",
            committer.clone(),
            "missingAuthor: invalid format - expected 'author' line",
        ),
        (
            "uncommitted",
            author.clone(),
            "missingCommitter: invalid format - expected 'committer' line",
        ),
        (
            "turned",
            format!("{committer}{author}"),
            "missingAuthor: invalid format - expected 'author' line",
        ),
        (
            "parted",
            format!("{author}encoding UTF-8\n{committer}"),
            "missingCommitter: invalid format - expected 'committer' line",
        ),
    ] {
        let (made, taken, said) = pushed(name, &lines);
        assert!(!taken, "{name}");
        let expected = format!("remote: error: object {made}: {why}");
        assert!(said.contains(&expected), "{said}");
    }
    let (made, taken, said) = pushed("whole", &format!("{author}{committer}encoding UTF-8\n"));
    assert!(taken, "{said}");
    let main = git(&["ls-remote", &url, "refs/heads/main"]);
    assert!(main.starts_with(&made), "{main}");
}
