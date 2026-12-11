//! `alt fetch`, `fetch -p` and `fetch --prune` beside git's, each from a
//! server of its own that starts as the other's: what each says on
//! stderr, its exit code, and the refs it leaves.

use crate::like_git::{alt, git, ok};
use crate::push_forms::{Served, served};

/// Runs `args` in both servers, as git, with a fixed date.
fn on_servers(s: &Served, args: &[&str]) {
    for server in &s.servers {
        let done = alt_testutil::git_command()
            .current_dir(server)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_DATE", "1700000100 +0000")
            .args(args)
            .output()
            .unwrap();
        ok(done);
    }
}

/// The refs here under `refs/remotes/` and `refs/tags/`, and where each
/// points, the same in both.
fn same_refs(s: &Served) -> String {
    let args = [
        "for-each-ref",
        "--format=%(refname) %(objectname) %(symref)",
        "refs/remotes/",
        "refs/tags/",
    ];
    let listed = ok(git(&s.pair.git, &args));
    assert_eq!(ok(alt(&s.pair.alt, &args)), listed);
    listed
}

#[test]
fn fetch_says_what_it_writes_and_prunes_as_git_says_it() {
    let s = served();
    s.same(&["push", "origin", "main", "feat"], 0);
    on_servers(&s, &["branch", "a-longer-branch-name", "main"]);
    on_servers(&s, &["branch", "-D", "f2"]);
    on_servers(&s, &["tag", "lt", "main"]);
    on_servers(&s, &["tag", "-a", "-m", "on the server", "at", "feat"]);
    // a tag that points at nothing here is not followed
    on_servers(&s, &["update-ref", "refs/heads/gone", "main"]);
    s.same(&["fetch", "origin"], 0);
    same_refs(&s);
    on_servers(&s, &["branch", "-D", "gone"]);
    on_servers(&s, &["update-ref", "refs/heads/main", "main~1"]);
    // the remote's HEAD here, pointed at a branch the remote no longer has
    s.pair.both(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/gone",
    ]);
    let said = s.same(&["fetch", "-p"], 0);
    assert!(said.contains(" - [deleted]         (none)"), "{said}");
    assert!(
        said.contains("has become dangling after refs/remotes/origin/gone was deleted"),
        "{said}"
    );
    assert!(said.contains("(forced update)"), "{said}");
    same_refs(&s);
    assert_eq!(s.same(&["fetch", "-p"], 0), "");
    s.pair.both(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);

    // the configuration prunes where the command line does not say
    on_servers(&s, &["branch", "-D", "feat"]);
    s.pair.both(&["config", "remote.origin.prune", "true"]);
    s.same(&["fetch", "--no-prune"], 0);
    assert!(same_refs(&s).contains("refs/remotes/origin/feat "));
    s.same(&["fetch"], 0);
    assert!(!same_refs(&s).contains("refs/remotes/origin/feat "));
    s.pair.both(&["config", "remote.origin.prune", "false"]);
    s.pair.both(&["config", "fetch.prune", "true"]);
    on_servers(&s, &["branch", "-D", "a-longer-branch-name"]);
    s.same(&["fetch", "--prune", "origin"], 0);
    same_refs(&s);
}

#[test]
fn a_refspec_that_does_not_force_refuses_what_is_no_fast_forward() {
    let s = served();
    s.same(&["push", "origin", "main"], 0);
    s.same(&["fetch"], 0);
    on_servers(&s, &["update-ref", "refs/heads/main", "main~1"]);
    on_servers(&s, &["update-ref", "refs/heads/f2", "main"]);
    let said = s.same(
        &[
            "fetch",
            "origin",
            "main:refs/remotes/origin/main",
            "f2:refs/remotes/origin/f2",
        ],
        1,
    );
    assert!(
        said.contains(" ! [rejected] main       -> origin/main  (non-fast-forward)"),
        "{said}"
    );
    same_refs(&s);
    s.same(&["fetch", "origin", "+main:refs/remotes/origin/main"], 0);
    same_refs(&s);
    // a branch fetched into the one checked out is refused, naming where
    let args = ["fetch", "origin", "f2:refs/heads/main"];
    let said = crate::like_git::fails(alt(&s.pair.alt, &args), 128);
    let git_said = crate::like_git::fails(git(&s.pair.git, &args), 128);
    let at = |root: &std::path::Path| std::fs::canonicalize(root).unwrap().display().to_string();
    let refused = "fatal: refusing to fetch into branch 'refs/heads/main' checked out at";
    assert!(
        said.starts_with(&format!("{refused} '{}'\n", at(&s.pair.alt))),
        "{said}"
    );
    assert!(
        git_said.starts_with(&format!("{refused} '{}'\n", at(&s.pair.git))),
        "{git_said}"
    );
    same_refs(&s);
}
