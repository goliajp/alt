//! `alt branch -d`, `-D` and `--list` beside git's: a branch that is not
//! merged is kept unless the deletion is forced, and branches are listed
//! by pattern.

use crate::like_git::{Pair, alt, fails, git, ok, told};
use crate::twin::placed;

/// A pair with `main` and a branch `side` one commit ahead of it.
fn ahead() -> Pair {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all("first");
    pair.both(&["branch", "merged"]);
    pair.both(&["switch", "-c", "side"]);
    pair.write("b", "b\n");
    pair.commit_all("second");
    pair.both(&["switch", "main"]);
    pair
}

#[test]
fn a_branch_that_is_not_merged_is_kept_and_its_commit_with_it() {
    let pair = ahead();
    let tip = ok(alt(&pair.alt, &["rev-parse", "side"]));
    for args in [
        &["branch", "-d", "side"][..],
        &["branch", "--delete", "side"],
    ] {
        let said = fails(alt(&pair.alt, args), 1);
        let git_said = fails(git(&pair.git, args), 1);
        let first = |said: &str| said.lines().next().unwrap_or_default().to_owned();
        assert_eq!(first(&said), first(&git_said), "{args:?}");
        assert_eq!(first(&said), "error: the branch 'side' is not fully merged");
        assert!(
            said.contains("hint: If you are sure you want to delete it, run 'alt branch -D side'"),
            "{said}"
        );
    }
    assert_eq!(ok(alt(&pair.alt, &["rev-parse", "side"])), tip);
    let shown = ok(alt(&pair.alt, &["cat-file", "-t", tip.trim()]));
    assert_eq!(shown, "commit\n");
    pair.both(&["config", "advice.forceDeleteBranch", "false"]);
    let said = fails(alt(&pair.alt, &["branch", "-d", "side"]), 1);
    assert_eq!(
        told(&said),
        "error: the branch 'side' is not fully merged\n"
    );
}

#[test]
fn a_forced_deletion_takes_the_branch_as_git_does() {
    for args in [
        &["branch", "-D", "side"][..],
        &["branch", "-d", "--force", "side"],
        &["branch", "--delete", "--force", "side"],
        &["branch", "-df", "side"],
    ] {
        let pair = ahead();
        let said = pair.same(args);
        assert!(said.starts_with("Deleted branch side (was "), "{said}");
        pair.same_failure(&["rev-parse", "--verify", "--quiet", "side"], 1);
    }
}

#[test]
fn a_merged_branch_goes_and_the_rest_are_said_of() {
    let pair = ahead();
    let said = pair.same(&["branch", "-d", "merged"]);
    assert!(said.starts_with("Deleted branch merged (was "), "{said}");
    pair.both(&["branch", "again"]);
    let said = pair.same(&["branch", "-d", "nothing", "again", "side"]);
    assert!(said.starts_with("Deleted branch again (was "), "{said}");
    let said = fails(alt(&pair.alt, &["branch", "-d", "nothing"]), 1);
    let git_said = fails(git(&pair.git, &["branch", "-d", "nothing"]), 1);
    assert_eq!(told(&said), git_said);
    let said = fails(alt(&pair.alt, &["branch", "-d", "main"]), 1);
    let git_said = fails(git(&pair.git, &["branch", "-d", "main"]), 1);
    assert_eq!(placed(&pair, told(&said)), placed(&pair, &git_said));
    assert!(git_said.starts_with("error: cannot delete branch 'main' used by worktree at '"));
    let said = pair.same_failure(&["branch", "-d"], 128);
    assert_eq!(said, "fatal: branch name required\n");
}

#[test]
fn a_branch_with_an_upstream_is_held_to_it() {
    let pair = ahead();
    // `side` follows `up`, which has its commit while HEAD has not
    pair.both(&["branch", "up", "side"]);
    pair.both(&["config", "branch.side.remote", "."]);
    pair.both(&["config", "branch.side.merge", "refs/heads/up"]);
    let args = ["branch", "-d", "side"];
    let (a, g) = pair.run(&args);
    assert_eq!(a.status.code(), Some(0));
    assert_eq!((a.stdout, a.stderr), (g.stdout, g.stderr));
    // `merged` follows `side2`, which lacks the commit HEAD has
    pair.both(&["switch", "-c", "side2", "merged"]);
    pair.write("c", "c\n");
    pair.commit_all("third");
    pair.both(&["switch", "main"]);
    pair.both(&["branch", "low", "merged"]);
    pair.both(&["config", "branch.side2.remote", "."]);
    pair.both(&["config", "branch.side2.merge", "refs/heads/low"]);
    pair.both(&["merge", "side2"]);
    let (a, g) = pair.run(&["branch", "-d", "side2"]);
    assert_eq!(a.status.code(), Some(1));
    let warned = String::from_utf8(a.stderr).unwrap();
    let git_warned = String::from_utf8(g.stderr).unwrap();
    assert!(
        warned.starts_with("warning: not deleting branch 'side2'"),
        "{warned}"
    );
    let first = |said: &str| said.lines().take(3).collect::<Vec<_>>().join("\n");
    assert_eq!(first(&warned), first(&git_warned));
}

#[test]
fn branches_are_listed_by_pattern() {
    let pair = ahead();
    for name in ["feat/a", "feat/b", "other"] {
        pair.both(&["branch", name]);
    }
    let all = "  feat/a\n  feat/b\n* main\n  merged\n  other\n  side\n";
    assert_eq!(pair.same(&["branch"]), all);
    assert_eq!(pair.same(&["branch", "--list"]), all);
    assert_eq!(pair.same(&["branch", "-l"]), all);
    assert_eq!(
        pair.same(&["branch", "-l", "feat/*"]),
        "  feat/a\n  feat/b\n"
    );
    assert_eq!(
        pair.same(&["branch", "--list", "feat/*", "oth*"]),
        "  feat/a\n  feat/b\n  other\n"
    );
    assert_eq!(pair.same(&["branch", "--list", "*a"]), "  feat/a\n");
    assert_eq!(pair.same(&["branch", "--list", "m*"]), "* main\n  merged\n");
    assert_eq!(pair.same(&["branch", "--list", "nothing"]), "");
}

/// With HEAD on a branch not yet born, a branch merged to its upstream
/// goes, and git 2.56 says nothing of HEAD: there is no HEAD to compare.
#[test]
fn a_branch_merged_to_its_upstream_goes_quietly_while_head_is_unborn() {
    let pair = ahead();
    pair.both(&["branch", "up", "side"]);
    pair.both(&["config", "branch.side.remote", "."]);
    pair.both(&["config", "branch.side.merge", "refs/heads/up"]);
    pair.both(&["symbolic-ref", "HEAD", "refs/heads/unborn"]);
    let (a, g) = pair.run(&["branch", "-d", "side"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    assert_eq!(String::from_utf8(a.stderr).unwrap(), "");
    assert_eq!(
        (a.stdout, String::new()),
        (g.stdout, String::from_utf8(g.stderr).unwrap())
    );
    // one with no upstream is held to HEAD, which has nothing: it stays
    let (a, g) = pair.run(&["branch", "-d", "merged"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    let first = |said: Vec<u8>| {
        String::from_utf8(said)
            .unwrap()
            .lines()
            .next()
            .map(str::to_owned)
    };
    assert_eq!(first(a.stderr), first(g.stderr));
    ok(alt(&pair.alt, &["rev-parse", "--verify", "merged"]));
}
