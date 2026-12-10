//! `alt symbolic-ref` with any ref beside git's: read, set and delete,
//! and the HEAD of a remote as an import and a clone leave it.

use crate::like_git::{alt, git, ok};
use crate::twin::history;
use crate::wire_test_server;

#[test]
fn a_symbolic_ref_is_set_read_and_deleted_as_git_does_it() {
    let pair = history();
    pair.both(&["symbolic-ref", "refs/foo", "refs/heads/side"]);
    pair.both(&["symbolic-ref", "-m", "why", "refs/bar", "refs/foo"]);
    pair.both(&["symbolic-ref", "FOO", "bar"]);
    for read in [
        &["refs/foo"][..],
        &["--short", "refs/foo"],
        &["refs/bar"],
        &["--no-recurse", "refs/bar"],
        &["--short", "--no-recurse", "refs/bar"],
        &["FOO"],
        &["-q", "refs/foo"],
    ] {
        pair.same(&[&["symbolic-ref"], read].concat());
    }
    for (refused, code) in [
        (&["refs/heads/main"][..], 128),
        (&["nope"], 128),
        (&["-q", "nope"], 1),
        (&["HEAD", "notrefs"], 128),
        (&["HEAD", "refs/heads/bad..name"], 128),
        (&["refs/x", "refs/heads/a b"], 128),
        (&["-d", "HEAD"], 128),
        (&["-d", "refs/heads/side"], 128),
        (&["-d", "-q", "nope"], 128),
    ] {
        pair.same_failure(&[&["symbolic-ref"], refused].concat(), code);
    }
    pair.both(&["symbolic-ref", "-d", "refs/foo"]);
    pair.same_failure(&["symbolic-ref", "refs/foo"], 128);
    pair.same_failure(&["symbolic-ref", "-d", "refs/foo"], 128);
    // a ref chained to one gone is no symbolic ref to read through
    pair.same(&["symbolic-ref", "--no-recurse", "refs/bar"]);

    // HEAD of this workspace onto a branch not yet made, and back
    pair.both(&["symbolic-ref", "HEAD", "refs/heads/new"]);
    assert_eq!(pair.same(&["symbolic-ref", "--short", "HEAD"]), "new\n");
    pair.both(&["symbolic-ref", "HEAD", "refs/heads/main"]);
    assert_eq!(
        pair.same(&["rev-parse", "HEAD"]),
        pair.same(&["rev-parse", "main"])
    );
}

#[test]
fn the_head_of_a_remote_is_the_one_git_has_after_an_import_and_a_clone() {
    let pair = history();
    let server = alt_os::temp::tempdir().unwrap();
    let bare = server.path().join("server.git");
    let cloned = server.path().join("cloned");
    ok(git(
        server.path(),
        &[
            "clone",
            "-q",
            "--bare",
            pair.git.to_str().unwrap(),
            "server.git",
        ],
    ));
    ok(git(server.path(), &["clone", "-q", "server.git", "cloned"]));
    let remote_head = ["symbolic-ref", "refs/remotes/origin/HEAD"];
    let git_said = ok(git(&cloned, &remote_head));
    assert_eq!(git_said, "refs/remotes/origin/main\n");
    let short = ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"];
    assert_eq!(ok(git(&cloned, &short)), "origin/main\n");

    let imported = server.path().join("imported");
    ok(alt(&cloned, &["import", imported.to_str().unwrap()]));
    assert_eq!(ok(alt(&imported, &remote_head)), git_said);
    assert_eq!(ok(alt(&imported, &short)), "origin/main\n");

    let url = wire_test_server::spawn(bare);
    ok(alt(server.path(), &["clone", &url, "alt-cloned"]));
    let alt_cloned = server.path().join("alt-cloned");
    assert_eq!(ok(alt(&alt_cloned, &remote_head)), git_said);
    assert_eq!(ok(alt(&alt_cloned, &short)), "origin/main\n");
}
