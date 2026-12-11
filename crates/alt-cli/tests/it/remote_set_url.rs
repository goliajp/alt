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

/// `config` of a remote's `url`, `pushurl` and `fetch` writes what the
/// remote is, as git's writes it: read back by `config --get` and
/// `remote -v`, refused alike where a variable has several values.
#[test]
fn config_of_a_remote_changes_the_remote_as_git_changes_it() {
    let pair = Pair::new();
    pair.both(&["remote", "add", "origin", "../o.git"]);
    let main = "+refs/heads/main:refs/remotes/origin/main";
    let dev = "+refs/heads/dev:refs/remotes/origin/dev";
    for (args, code) in [
        (&["config", "remote.origin.url", "../x.git"][..], 0),
        (&["config", "remote.origin.pushurl", "../p.git"], 0),
        (&["config", "--unset", "remote.origin.pushurl"], 0),
        (&["config", "--unset", "remote.origin.pushurl"], 5),
        (&["config", "--add", "remote.origin.url", "../y.git"], 0),
        (&["config", "remote.origin.url", "../z.git"], 5),
        (&["config", "--unset", "remote.origin.url"], 5),
        (
            &[
                "config",
                "--replace-all",
                "remote.origin.url",
                "../only.git",
            ],
            0,
        ),
        (&["config", "remote.origin.fetch", main], 0),
        (&["config", "--add", "remote.origin.fetch", dev], 0),
        (&["config", "remote.fresh.url", "../f.git"], 0),
        (&["config", "--unset-all", "remote.fresh.fetch"], 5),
    ] {
        pair.exact(args, code);
        pair.exact(&["remote", "-v"], 0);
        for key in ["url", "pushurl", "fetch"] {
            let key = format!("remote.origin.{key}");
            let (a, g) = pair.run(&["config", "--get", &key]);
            assert_eq!(a.status.code(), g.status.code(), "{args:?} {key}");
            assert_eq!(a.stdout, g.stdout, "{args:?} {key}");
        }
    }
    assert_eq!(
        pair.exact(&["remote", "-v"], 0),
        "fresh\t../f.git (fetch)\nfresh\t../f.git (push)\n\
         origin\t../only.git (fetch)\norigin\t../only.git (push)\n"
    );
    assert_eq!(
        pair.exact(&["config", "--get", "remote.origin.fetch"], 0),
        format!("{dev}\n")
    );
}

/// What `config` sets of a remote is what a fetch and a push go by.
#[test]
fn a_fetch_and_a_push_go_by_what_config_set_of_the_remote() {
    let s = served();
    let root = &s.pair.alt;
    let dir = alt_os::temp::tempdir().unwrap();
    let other = dir.path().join("other.git");
    let made = alt_testutil::git_command()
        .args(["clone", "-q", "--bare"])
        .arg(&s.servers[0])
        .arg(&other)
        .output()
        .unwrap();
    ok(made);
    let other_url = crate::wire_test_server::spawn(other.clone());
    ok(alt(root, &["config", "remote.origin.pushurl", &other_url]));
    ok(alt(root, &["push", "origin", "main"]));
    let here = ok(alt(root, &["rev-parse", "main"]));
    assert_eq!(ok(git(&other, &["rev-parse", "main"])), here);

    // a fetch from where the URL now points, by the refspec set
    ok(git(&other, &["branch", "late", "main"]));
    ok(git(&other, &["branch", "skipped", "main"]));
    ok(alt(root, &["config", "remote.origin.url", &other_url]));
    let late = "+refs/heads/late:refs/remotes/origin/late";
    ok(alt(root, &["config", "remote.origin.fetch", late]));
    ok(alt(root, &["fetch", "origin"]));
    assert_eq!(ok(alt(root, &["rev-parse", "origin/late"])), here);
    let skipped = alt(root, &["rev-parse", "--verify", "-q", "origin/skipped"]);
    assert_eq!(skipped.status.code(), Some(1));
}
