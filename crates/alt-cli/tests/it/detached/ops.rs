//! What each command says and does on a detached HEAD, beside git: the
//! commit moves HEAD alone, said as `detached HEAD`, and what needs a
//! branch is refused in git's words.

use super::{Both, ended, last_logged};
use crate::like_git::{alt, git, ok};

/// Writes `content` at `path` in both trees.
fn write(both: &Both, path: &str, content: &str) {
    for root in [&both.alt, &both.git] {
        std::fs::write(root.join(path), content).unwrap();
    }
}

/// `args` in both ends with `code` and says the same, and the first
/// line of `status` is the same after it. HEAD's log is not compared:
/// git logs the commit `revert --continue` makes as `commit`, alt as
/// `revert`.
fn said_alike(both: &Both, args: &[&str], code: i32) {
    let (a, g) = both.run(args);
    assert_eq!(ended(&a), ended(&g), "{args:?}");
    assert_eq!(a.status.code(), Some(code), "{args:?}");
    let first = |o: std::process::Output| ok(o).lines().next().unwrap_or_default().to_owned();
    let status = |root| first(alt(root, &["status"]));
    assert_eq!(status(&both.alt), first(git(&both.git, &["status"])));
}

/// The branch heads, which nothing done on a detached HEAD moves.
fn heads(both: &Both) -> String {
    ok(alt(&both.alt, &["for-each-ref", "refs/heads"]))
}

#[test]
fn a_commit_moves_head_alone_and_says_detached_head() {
    let both = Both::new();
    both.both(&["checkout", "v1"]);
    let branches = heads(&both);
    write(&both, "a", "d2\n");
    both.both(&["add", "a"]);
    both.exact(&["commit", "-m", "d2"], 0);
    write(&both, "b", "amended\n");
    both.both(&["add", "b"]);
    both.exact(&["commit", "--amend", "-m", "x6b"], 0);
    assert_eq!(heads(&both), branches);
    write(&both, "a", "d3\n");
    both.both(&["add", "a"]);
    let said = ok(alt(&both.alt, &["commit", "-m", "d3", "--json"]));
    ok(git(&both.git, &["commit", "-q", "-m", "d3"]));
    assert!(said.contains("\"branch\":null"), "{said}");
    both.same_head(&["commit", "-m", "d3"]);
    let said = ok(alt(&both.alt, &["commit", "--amend", "-m", "d4", "--json"]));
    ok(git(&both.git, &["commit", "-q", "--amend", "-m", "d4"]));
    assert!(said.contains("\"branch\":null"), "{said}");
    both.same_head(&["commit", "--amend"]);
    assert_eq!(heads(&both), branches);
}

#[test]
fn a_pick_and_a_revert_say_detached_head() {
    let both = Both::new();
    both.both(&["checkout", "v1"]);
    let branches = heads(&both);
    both.exact(&["cherry-pick", "main"], 0);
    both.exact(&["revert", "--no-edit", "HEAD"], 0);
    let said = ok(alt(&both.alt, &["revert", "HEAD", "--json"]));
    ok(git(&both.git, &["revert", "--no-edit", "HEAD"]));
    assert!(said.contains("\"branch\":null"), "{said}");
    both.same_head(&["revert", "HEAD"]);
    assert_eq!(heads(&both), branches);
}

/// Stops two picks and a revert where HEAD is, and concludes them as
/// git does: by `--continue` or by a commit.
fn stop_and_conclude(both: &Both) {
    write(both, "a", "ours\n");
    both.both(&["add", "a"]);
    both.exact(&["commit", "-m", "ours"], 0);
    // the change of `main` to `a` meets this one
    let (a, g) = both.run(&["cherry-pick", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    write(both, "a", "resolved\n");
    both.both(&["add", "a"]);
    both.exact(&["cherry-pick", "--continue"], 0);
    // and by a commit
    write(both, "b", "apart\n");
    both.both(&["add", "b"]);
    both.exact(&["commit", "-m", "apart"], 0);
    let (a, g) = both.run(&["cherry-pick", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    write(both, "a", "again\n");
    both.both(&["add", "a"]);
    both.exact(&["commit", "-m", "picked"], 0);
    // a revert that stopped, concluded with no date said
    let (a, g) = both.run(&["revert", "--no-edit", "HEAD~2"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    write(both, "a", "reverted\n");
    both.both(&["add", "a"]);
    said_alike(both, &["revert", "--continue"], 0);
}

#[test]
fn a_pick_that_stopped_is_concluded_on_the_detached_head() {
    let both = Both::new();
    both.both(&["checkout", "v1"]);
    stop_and_conclude(&both);
}

#[test]
fn a_pick_that_stopped_is_concluded_on_a_branch() {
    let both = Both::new();
    both.both(&["switch", "-c", "topic", "v1"]);
    stop_and_conclude(&both);
}

#[test]
fn a_merge_and_a_reset_move_head_and_log_as_git_does() {
    let both = Both::new();
    both.both(&["checkout", "HEAD~2"]);
    let branches = heads(&both);
    let commit = |args: &[&str]| (ok(alt(&both.alt, args)), ok(git(&both.git, args)));
    // what a fast-forward says is alt's own; where it goes and its log
    // are git's
    let (a, g) = both.run(&["merge", "origin/old"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    both.same_head(&["merge", "origin/old"]);
    let (ours, theirs) = commit(&["rev-parse", "HEAD"]);
    assert_eq!(ours, theirs);
    let (_, c1) = commit(&["rev-parse", "HEAD~1"]);
    both.exact(&["reset", "--hard", c1.trim_end()], 0);
    // the word typed for the commit is logged by the commit's id
    let (a, g) = both.run(&["reset", "--hard", "v1"]);
    assert_eq!(ended(&a), ended(&g));
    both.both(&["checkout", "HEAD~1"]);
    let (a, g) = both.run(&["merge", "--no-ff", "--no-edit", "v1"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    both.same_head(&["merge", "--no-ff", "v1"]);
    let (ours, theirs) = commit(&["log", "-1", "--format=%s"]);
    assert_eq!(ours, theirs);
    assert_eq!(theirs, "Merge tag 'v1' into HEAD\n");
    assert_eq!(heads(&both), branches);
}

#[test]
fn a_stash_is_of_no_branch() {
    let both = Both::new();
    both.both(&["checkout", "v2"]);
    write(&both, "b", "changed\n");
    both.exact(&["stash"], 0);
    both.exact(&["stash", "list"], 0);
    write(&both, "b", "again\n");
    both.both(&["add", "b"]);
    both.exact(&["stash", "push", "-m", "mine"], 0);
    both.exact(&["stash", "list"], 0);
}

#[test]
fn what_needs_a_branch_is_refused_in_git_words() {
    let both = Both::new();
    both.both(&["checkout", "v1"]);
    let branches = heads(&both);
    both.exact(&["push"], 128);
    both.exact(&["push", "origin"], 128);
    both.exact(&["branch", "-m", "zz"], 128);
    assert_eq!(heads(&both), branches);
}

#[test]
fn reads_of_head_name_no_branch() {
    let both = Both::new();
    both.both(&["checkout", "v1"]);
    for args in [
        &["log", "--oneline", "--decorate", "-n", "1"][..],
        &["status", "--porcelain=v2", "--branch"],
        &["branch", "--show-current"],
        &["for-each-ref", "--format=%(HEAD) %(refname)", "refs/heads"],
        &["status", "-sb"],
        &["branch"],
        &["rev-parse", "--abbrev-ref", "HEAD"],
        &["rev-parse", "--symbolic-full-name", "HEAD"],
    ] {
        both.exact(args, 0);
    }
    both.both(&["checkout", "v2"]);
    for args in [
        &["log", "--oneline", "--decorate", "-n", "1"][..],
        &["log", "--oneline", "--decorate=full", "-n", "2"],
        &[
            "log",
            "--oneline",
            "--decorate=short",
            "--no-decorate",
            "-n",
            "1",
        ],
        &["log", "--pretty=raw", "--decorate", "-n", "1"],
        &["log", "--pretty=oneline", "--decorate=no", "-n", "1"],
    ] {
        both.exact(args, 0);
    }
    // on a branch, HEAD points at it
    both.both(&["checkout", "main"]);
    both.exact(&["log", "--oneline", "--decorate", "-n", "1"], 0);
    both.exact(&["log", "--oneline", "--decorate=full", "-n", "1"], 0);
    both.both(&["checkout", "v2"]);
    // the workspace beside git's working tree: on no branch at the commit
    let listed = ok(alt(&both.alt, &["workspace", "list", "--porcelain"]));
    let theirs = ok(git(&both.git, &["worktree", "list", "--porcelain"]));
    let tail = |listed: &str| {
        listed
            .lines()
            .skip(1)
            .filter(|l| !l.starts_with("name "))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(tail(&listed), tail(&theirs));
}

#[test]
fn nothing_said_in_another_workspace_names_its_head() {
    let both = Both::new();
    let trees = crate::scene::Scene::new();
    let (ours, theirs) = (trees.path().join("ours"), trees.path().join("theirs"));
    ok(alt(
        &both.alt,
        &["workspace", "add", "ws", ours.to_str().unwrap()],
    ));
    ok(git(
        &both.git,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "ws",
            theirs.to_str().unwrap(),
        ],
    ));
    let run = |args: &[&str]| (alt(&ours, args), git(&theirs, args));
    let exact = |args: &[&str], code: i32| {
        let (a, g) = run(args);
        assert_eq!(ended(&a), ended(&g), "{args:?}");
        assert_eq!(a.status.code(), Some(code), "{args:?}");
        let said = format!("{}{}", ended(&a).1, ended(&a).2);
        assert!(!said.contains("workspaces/"), "{args:?}: {said}");
        assert_eq!(last_logged(&ours), last_logged(&theirs), "{args:?}");
    };
    exact(&["checkout", "-q", "v1"], 0);
    for root in [&ours, &theirs] {
        std::fs::write(root.join("w"), "ws\n").unwrap();
    }
    let (a, g) = run(&["add", "w"]);
    ok(a);
    ok(g);
    exact(&["commit", "-m", "in ws"], 0);
    exact(&["cherry-pick", "main"], 0);
    exact(&["revert", "--no-edit", "HEAD"], 0);
    let back = ok(git(&theirs, &["rev-parse", "HEAD~1"]));
    exact(&["reset", "--hard", back.trim_end()], 0);
    for root in [&ours, &theirs] {
        std::fs::write(root.join("b"), "stashed\n").unwrap();
    }
    exact(&["stash"], 0);
    exact(&["stash", "list"], 0);
    exact(&["push"], 128);
    exact(&["branch", "-m", "zz"], 128);
    for args in [
        &["status"][..],
        &["status", "-sb"],
        &["status", "--porcelain=v2", "--branch"],
        &["branch", "--show-current"],
        &["rev-parse", "--abbrev-ref", "HEAD"],
        &["rev-parse", "--symbolic-full-name", "HEAD"],
        &["log", "--oneline", "--decorate", "-n", "2"],
        &["for-each-ref", "--format=%(HEAD) %(refname)", "refs/heads"],
    ] {
        exact(args, 0);
    }
    exact(&["symbolic-ref", "HEAD"], 128);
    let (a, g) = run(&["merge", "--no-ff", "--no-edit", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    let (a, g) = run(&["log", "-1", "--format=%s"]);
    assert_eq!(ok(a), ok(g));
    let said = ok(alt(
        &ours,
        &["commit", "--allow-empty", "-m", "j", "--json"],
    ));
    assert!(said.contains("\"branch\":null"), "{said}");
    assert!(!said.contains("workspaces/"), "{said}");
    let listed = ok(alt(&ours, &["branch", "--json"]));
    assert!(!listed.contains("workspaces/"), "{listed}");
}
