//! The commits the pages of what changed are held to Git by.
use super::super::pages::{init, write};
use crate::database::git::{ok, text};
use std::path::Path;

pub(super) const LATIN: &[u8] = b"caf\xe9.txt";
pub(super) const SPECIAL: &str = "sp ace&?#%+\u{e9} \"q\".txt";
/// a commit of another repository, which a link names
pub(super) const ELSEWHERE: &str = "0123456789abcdef0123456789abcdef01234567";

pub(super) struct Made {
    pub(super) first: String,
    pub(super) second: String,
    pub(super) side: String,
    pub(super) merge: String,
    pub(super) nothing: String,
    /// of a branch that was pushed and deleted again
    pub(super) gone: String,
}

/// Two commits that between them add, delete, change, rename and change the
/// mode of files with names of every kind, a merge and a commit of nothing,
/// made in `work` and pushed.
pub(super) fn made(work: &Path, token: &str, url: &str) -> Made {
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
