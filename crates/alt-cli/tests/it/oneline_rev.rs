//! `:/<text>` names the youngest commit whose message matches, beside
//! git: searched from HEAD and every ref, by the date of each commit, or
//! with `<rev>^{/<text>}` from that revision alone.

use crate::detached::ended;
use crate::like_git::{Pair, alt, git, ok};

/// c1 to c4 on `main` and c5, c6 on `side`, each a little after the one
/// before but c5, which is between c3 and c4.
fn history() -> Pair {
    let pair = Pair::new();
    let commit = |file: &str, message: &str, time: u64| {
        pair.write(file, &format!("{message}\n"));
        pair.commit_all_at(message, time);
    };
    commit("f", "c1 first", 1_700_000_000);
    commit("f", "c2 second\n\nbody has fix", 1_700_000_100);
    commit("f", "!bang c3", 1_700_000_200);
    pair.both(&["branch", "side"]);
    commit("f", "c4 main", 1_700_000_300);
    pair.both(&["switch", "side"]);
    commit("g", "c5 side newer than c3", 1_700_000_250);
    commit("g", "WIP c6 side newest", 1_700_000_400);
    pair.both(&["switch", "main"]);
    pair
}

#[test]
fn a_message_names_the_youngest_commit_that_has_it() {
    let pair = history();
    for text in [
        "c",
        "c2",
        "second",
        "fix",
        "^c",
        "c[0-9] (first|main)",
        "side newer",
        // alt keeps its metadata as notes, whose commits a ref names as
        // well: what is to leave them out names them, as it would in git
        "!-(WIP|Notes added by)",
        "!!bang",
        // none, as for git: no match, a pattern that is none, a `!` it
        // keeps for later, and what follows the text is of it
        "nomatch",
        "(",
        "!bang",
        "!-(c|Notes added by)",
        "c2~1",
    ] {
        let spec = format!(":/{text}");
        pair.same(&["rev-parse", "--verify", "-q", &spec]);
        pair.same(&["log", "-1", "--format=%H %s", &spec]);
    }
    pair.exact(&["show", "-s", "--format=%s", ":/first"], 0);
    pair.exact(&["reset", "--hard", ":/c2"], 0);
    let logged = |o| ok(o);
    assert_eq!(
        logged(alt(&pair.alt, &["reflog", "-n", "1"])),
        logged(git(&pair.git, &["reflog", "-n", "1"]))
    );
}

#[test]
fn commits_of_one_date_are_taken_head_first_then_refs_from_the_last() {
    let pair = Pair::new();
    pair.write("f", "1\n");
    pair.commit_all("base x");
    pair.both(&["branch", "a"]);
    pair.both(&["branch", "z"]);
    for (branch, message) in [("a", "on a x"), ("z", "on z x"), ("main", "on main x")] {
        pair.both(&["switch", branch]);
        pair.write("f", &format!("{branch}\n"));
        pair.commit_all(message);
    }
    let found = |pair: &Pair| pair.exact(&["log", "-1", "--format=%s", ":/x"], 0);
    assert_eq!(found(&pair), "on main x\n");
    pair.both(&["switch", "a"]);
    assert_eq!(found(&pair), "on a x\n");
    pair.both(&["switch", "--detach", "z"]);
    assert_eq!(found(&pair), "on z x\n");
    // a stash is a ref too
    pair.write("f", "s\n");
    pair.both(&["stash", "-q", "-m", "stashed x"]);
    assert_eq!(
        pair.exact(&["log", "-1", "--format=%s", ":/stashed"], 0),
        "On (no branch): stashed x\n"
    );
}

#[test]
fn a_workspace_searches_from_its_own_head() {
    let pair = history();
    let trees = crate::scene::Scene::new();
    let (ours, theirs) = (trees.path().join("a"), trees.path().join("g"));
    ok(alt(
        &pair.alt,
        &["workspace", "add", "ws", ours.to_str().unwrap(), "--detach"],
    ));
    ok(git(
        &pair.git,
        &["worktree", "add", "--detach", theirs.to_str().unwrap()],
    ));
    for (tree, by) in [(&ours, alt as fn(&_, &_) -> _), (&theirs, git)] {
        std::fs::write(tree.join("h"), "h\n").unwrap();
        ok(by(tree, &["add", "h"]));
        ok(by(tree, &["commit", "-q", "-m", "only here"]));
    }
    let args = ["log", "-1", "--format=%s", ":/only"];
    let (a, g) = (alt(&ours, &args), git(&theirs, &args));
    assert_eq!(ended(&a), ended(&g));
    assert_eq!(ok(a), "only here\n");
    // the tree of the repository does not see what another one's HEAD has
    let (a, g) = pair.run(&args);
    assert_eq!(ended(&a).0, ended(&g).0);
    assert_eq!(ended(&a).0, Some(128));
}

#[test]
fn a_message_names_the_youngest_commit_from_a_revision_that_has_it() {
    let pair = history();
    let commit = |message: &str, time: u64| {
        pair.write("f", &format!("{message}\n"));
        pair.commit_all_at(message, time);
    };
    commit("fix: a}b", 1_700_000_500);
    commit("x~1 c7", 1_700_000_600);
    pair.both(&["tag", "-a", "-m", "tagged", "t", "HEAD~1"]);
    for spec in [
        "HEAD^{/c}",
        "HEAD^{/fix}",
        "HEAD^{/fix: a}b}",
        "HEAD^{/x~1}",
        "HEAD^{/}",
        "HEAD^{/!-c7}",
        "HEAD^{/!!bang}",
        "HEAD^{/^c[0-9] (first|main)}",
        "HEAD^{/c7$}",
        "HEAD~2^{/c}",
        "HEAD^{/c2}~1",
        "HEAD^{/c2}^",
        "HEAD^{/c2}^{tree}",
        "HEAD^{/c4}^{/c1}",
        "t^{/fix}",
        "t^{tree}^{/fix}",
        // from the branch and not from HEAD or any other ref
        "side^{/c}",
        "side^{/c4}",
        // none, as for git
        "HEAD^{/nomatch}",
        "HEAD^{/!bang}",
        "HEAD^{/(}",
        "HEAD^{/c}0",
    ] {
        pair.same(&["rev-parse", "--verify", "-q", spec]);
        // what log makes of a tree is not of this search
        if !spec.ends_with("^{tree}") {
            pair.same(&["log", "-1", "--format=%H %s", spec]);
        }
    }
    for spec in ["HEAD^{/fix}:f", "HEAD^{/fix: a}b}:f", "HEAD^{/c2}~1:f"] {
        pair.same(&["rev-parse", spec]);
        pair.exact(&["show", spec], 0);
        pair.exact(&["cat-file", "-p", spec], 0);
    }
    pair.exact(&["show", "-s", "--format=%s", "HEAD^{/fix: a}b}"], 0);
    pair.same(&["log", "--format=%s", "HEAD^{/c2}~1..HEAD"]);
    pair.exact(&["reset", "--hard", "HEAD^{/c2}"], 0);
    let logged = |o| ok(o);
    assert_eq!(
        logged(alt(&pair.alt, &["reflog", "-n", "1"])),
        logged(git(&pair.git, &["reflog", "-n", "1"]))
    );
}
