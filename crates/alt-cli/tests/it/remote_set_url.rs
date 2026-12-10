//! `alt remote set-url` beside git's: what each form leaves the remote's
//! URLs, what it refuses, and a push to each URL to push to.

use crate::like_git::{Pair, alt, git, ok};
use crate::push_forms::served;

#[test]
fn set_url_changes_the_urls_as_git_changes_them() {
    let pair = Pair::new();
    pair.both(&["remote", "add", "origin", "../o.git"]);
    let urls = |pair: &Pair| {
        let all = pair.exact(&["remote", "-v"], 0);
        for args in [
            &["remote", "get-url", "--all", "origin"][..],
            &["remote", "get-url", "--push", "--all", "origin"],
            &["remote", "get-url", "--push", "origin"],
        ] {
            pair.exact(args, 0);
        }
        all
    };
    for (args, code) in [
        (&["remote", "set-url", "origin", "../x.git"][..], 0),
        (&["remote", "set-url", "--push", "origin", "../p.git"], 0),
        (&["remote", "set-url", "--add", "origin", "../y.git"], 0),
        (&["remote", "set-url", "--delete", "origin", "y"], 0),
        (&["remote", "set-url", "--delete", "origin", "zzz"], 128),
        (&["remote", "set-url", "nope", "u"], 2),
        (&["remote", "set-url", "origin", "../a", "../b"], 128),
        (&["remote", "set-url", "origin", "../z", "../x.git"], 0),
        (
            &["remote", "set-url", "--add", "--push", "origin", "../q"],
            0,
        ),
        (&["remote", "set-url", "--push", "origin", "../r"], 128),
        (&["remote", "set-url", "--push", "origin", "../r", "q$"], 0),
        (
            &["remote", "set-url", "--push", "--delete", "origin", "zzz"],
            128,
        ),
        (
            &[
                "remote", "set-url", "--delete", "--push", "origin", "p\\.git",
            ],
            0,
        ),
        (
            &["remote", "set-url", "--delete", "--push", "origin", ".*"],
            0,
        ),
        (&["remote", "set-url", "--delete", "origin", ".*"], 128),
        (&["remote", "set-url", "--add", "origin", "../y2"], 0),
        (&["remote", "set-url", "origin", "../only"], 128),
        (&["remote", "set-url", "origin", "../w", "y["], 128),
        (
            &["remote", "set-url", "--add", "--delete", "origin", "a"],
            128,
        ),
    ] {
        pair.exact(args, code);
        urls(&pair);
    }
    assert_eq!(
        urls(&pair),
        "origin\t../z (fetch)\norigin\t../z (push)\norigin\t../y2 (push)\n"
    );
    for args in [
        &["remote", "set-url", "origin"][..],
        &["remote", "set-url", "origin", "a", "b", "c"],
        &["remote", "set-url", "--add", "origin", "a", "b"],
        &["remote", "set-url", "--delete", "origin"],
    ] {
        let (a, g) = pair.run(args);
        assert_eq!(
            (a.status.code(), g.status.code()),
            (Some(129), Some(129)),
            "{args:?}"
        );
    }
}

#[test]
fn a_push_goes_to_each_url_to_push_to() {
    let s = served();
    let dir = alt_os::temp::tempdir().unwrap();
    let third = dir.path().join("third.git");
    let made = alt_testutil::git_command()
        .args(["clone", "-q", "--bare"])
        .arg(&s.servers[0])
        .arg(&third)
        .output()
        .unwrap();
    ok(made);
    let third_url = crate::wire_test_server::spawn(third.clone());
    let root = &s.pair.alt;
    ok(alt(
        root,
        &["remote", "set-url", "--add", "--push", "origin", &s.urls[0]],
    ));
    ok(alt(
        root,
        &["remote", "set-url", "--add", "--push", "origin", &third_url],
    ));
    let said = ok(alt(
        root,
        &["remote", "get-url", "--push", "--all", "origin"],
    ));
    assert_eq!(said, format!("{}\n{third_url}\n", s.urls[0]));
    ok(alt(root, &["push", "origin", "main"]));
    let here = ok(alt(root, &["rev-parse", "main"]));
    for server in [&s.servers[0], &third] {
        let there = ok(git(server, &["rev-parse", "main"]));
        assert_eq!(there, here, "{}", server.display());
    }
}
