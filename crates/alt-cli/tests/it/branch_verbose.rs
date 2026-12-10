//! `alt branch` with `-a`, `-v` and `-vv` beside git's: the same lines
//! byte for byte, a branch another workspace has checked out marked `+`.

use crate::branch_start::cloned;
use crate::like_git::{alt, git, ok};

type Run = fn(&std::path::Path, &[&str]) -> std::process::Output;

#[test]
fn local_and_remote_branches_with_their_upstreams_are_listed_as_git_lists_them() {
    let pair = cloned();
    let both = |args: &[&str]| {
        let listed = ok(alt(&pair.alt, args));
        assert_eq!(listed, ok(git(&pair.git, args)), "{args:?}");
        listed
    };
    // a branch whose name is wider in columns than in letters, one ahead
    // of its upstream, one that follows a branch the remote no longer has
    pair.write("a", "3\n");
    for (root, run) in [(&pair.alt, alt as Run), (&pair.git, git as Run)] {
        ok(run(root, &["add", "a"]));
        ok(run(root, &["commit", "-q", "-m", "local\n\nbody"]));
        ok(run(root, &["branch", "wide-ü", "HEAD~1"]));
        ok(run(root, &["branch", "topic", "origin/topic"]));
        ok(run(root, &["branch", "-dr", "origin/topic"]));
    }
    for args in [
        &["branch"][..],
        &["branch", "-a"],
        &["branch", "-r"],
        &["branch", "-v"],
        &["branch", "--verbose"],
        &["branch", "-vv"],
        &["branch", "-a", "-v"],
        &["branch", "-r", "-v"],
        &["branch", "-avv"],
        &["branch", "--all", "--list", "*i*"],
        &["branch", "-v", "--list", "t*"],
    ] {
        both(args);
    }
    let listed = both(&["branch", "-avv"]);
    assert!(listed.contains("* main   "), "{listed}");
    assert!(
        listed.contains(" [origin/main: ahead 1] local\n"),
        "{listed}"
    );
    assert!(listed.contains(" [origin/topic: gone] third\n"), "{listed}");
    assert!(
        listed.contains("  remotes/origin/HEAD -> origin/main\n"),
        "{listed}"
    );
    let said = alt(&pair.alt, &["branch", "-a", "x"]);
    assert_eq!(
        said.status.code(),
        git(&pair.git, &["branch", "-a", "x"]).status.code()
    );
}

#[test]
fn a_branch_another_workspace_has_is_marked_with_where_it_is() {
    let pair = cloned();
    let dir = alt_os::temp::tempdir().unwrap();
    let (wa, wg) = (dir.path().join("wa"), dir.path().join("wg"));
    ok(alt(
        &pair.alt,
        &["workspace", "add", "w", wa.to_str().unwrap(), "side"],
    ));
    ok(git(
        &pair.git,
        &["worktree", "add", "-q", wg.to_str().unwrap(), "side"],
    ));
    let wa = std::fs::canonicalize(&wa).unwrap();
    let wg = std::fs::canonicalize(&wg).unwrap();
    let alt_listed = |root: &std::path::Path, args: &[&str]| {
        let listed = ok(alt(root, args));
        listed.replace(wa.to_str().unwrap(), "<tree>")
    };
    let git_listed = |root: &std::path::Path, args: &[&str]| {
        let listed = ok(git(root, args));
        listed.replace(wg.to_str().unwrap(), "<tree>")
    };
    for args in [&["branch"][..], &["branch", "-v"], &["branch", "-vv"]] {
        assert_eq!(
            alt_listed(&pair.alt, args),
            git_listed(&pair.git, args),
            "{args:?}"
        );
    }
    let listed = alt_listed(&pair.alt, &["branch", "-vv"]);
    assert!(listed.contains("+ side "), "{listed}");
    assert!(listed.contains(" (<tree>) "), "{listed}");
    // from the other workspace, the branch of the first is the one marked
    let main = std::fs::canonicalize(&pair.alt).unwrap();
    let listed = ok(alt(&wa, &["branch", "-vv"]));
    assert!(listed.contains("* side "), "{listed}");
    assert!(
        listed.contains("+ main ") && listed.contains(&format!("({})", main.display())),
        "{listed}"
    );
}
