//! A cherry-pick that stopped, concluded by `alt commit`: the commit keeps
//! the author of the commit picked and when it was written, as git's does.

use crate::cherry_pick_resume::{by_another_author, header, shown, stop};
use crate::cwd_paths::{Trees, git};
use crate::scan_daemon::output;
use crate::stopped_trees::{TREES, alike, commit, every, head, operation, remove, succeeded};

#[test]
fn a_commit_that_concludes_a_pick_keeps_its_author_as_in_git() {
    let trees = by_another_author();
    stop(&trees);
    trees.write("f.txt", "1\nresolved\n3\n");
    commit(&trees, "picked by hand");
    alike(&trees, "after the commit");
    assert_eq!(operation(&trees), "null");
    for tree in TREES {
        let (commit, picked) = (shown(&trees, tree, "HEAD"), shown(&trees, tree, "side"));
        assert_eq!(header(&commit, "author "), header(&picked, "author "));
        assert_eq!(header(&commit, "author ").0, "author another <a@e");
        assert_eq!(header(&commit, "committer ").0, "committer tester <t@e");
        assert!(commit.ends_with("\n\npicked by hand\n"), "{tree}: {commit}");
    }

    // the next commit is no pick, and is its committer's own
    trees.write("u.txt", "after the pick\n");
    commit(&trees, "after");
    for tree in TREES {
        let commit = shown(&trees, tree, "HEAD");
        assert_eq!(header(&commit, "author ").0, "author tester <t@e", "{tree}");
    }
}

#[test]
fn a_merge_is_refused_while_a_pick_waits_for_its_commit_as_in_git() {
    let trees = by_another_author();
    stop(&trees);
    // resolved to what the branch has: nothing is staged, and the pick waits
    trees.write("f.txt", "1\nmain\n3\n");
    assert_eq!(every(&trees, &["add", "f.txt"]), [Some(0); 3]);
    assert_eq!(succeeded(&trees, &["merge", "side"]), [false; 3]);
    alike(&trees, "after the refusal");
    assert_eq!(operation(&trees), r#"{"kind":"cherry-pick"}"#);
    let said = output(&trees.at("direct"), &["merge", "side"], false);
    let said = String::from_utf8_lossy(&said.stderr).into_owned();
    assert!(
        said.contains("merge: a cherry-pick is in progress"),
        "{said}"
    );
}

#[test]
fn a_commit_that_concludes_another_operation_is_not_the_picks() {
    let trees = by_another_author();
    stop(&trees);
    let at = trees.at("direct");
    std::fs::write(at.join("f.txt"), "1\nmain\n3\n").unwrap();
    assert!(output(&at, &["add", "f.txt"], false).status.success());
    // a revert that stops while the pick still waits: f.txt goes with the
    // commit that added it and was changed since
    let stopped = output(&at, &["revert", "HEAD~1"], false);
    assert_eq!(stopped.status.code(), Some(1));
    assert!(at.join(".alt/CHERRY_PICK_HEAD").exists());
    std::fs::write(at.join("f.txt"), "kept\n").unwrap();
    assert!(output(&at, &["add", "."], false).status.success());
    let done = output(&at, &["commit", "-m", "reverted by hand"], false);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let commit = shown(&trees, "direct", "HEAD");
    assert_eq!(header(&commit, "author ").0, "author tester <t@e");
}

/// What `args` says on standard error in each tree, git's with the name
/// of alt for its own.
fn said(trees: &Trees, args: &[&str]) -> [String; 3] {
    let text = |said: std::process::Output| String::from_utf8_lossy(&said.stderr).into_owned();
    [
        text(output(&trees.at("direct"), args, false)),
        text(output(&trees.at("served"), args, true)),
        text(git(&trees.at("git"), args)).replace("git c", "alt c"),
    ]
}

#[test]
fn a_pick_that_leaves_nothing_to_commit_stops_and_waits_as_in_git() {
    let trees = by_another_author();
    // the branch has by hand what the commit picked changes
    trees.write("f.txt", "1\nside by another\n3\n");
    commit(&trees, "the same by hand");
    let before: Vec<_> = TREES.iter().map(|tree| head(&trees, tree)).collect();
    let heads = || -> Vec<_> { TREES.iter().map(|tree| head(&trees, tree)).collect() };

    let [direct, served, theirs] = said(&trees, &["cherry-pick", "side"]);
    assert!(theirs.starts_with("The previous cherry-pick is now empty"));
    // alt goes on with its line about the request
    let as_git = |said: &str| said.starts_with(&theirs);
    assert!(as_git(&direct) && as_git(&served), "{direct}{served}");
    assert_eq!(operation(&trees), r#"{"kind":"cherry-pick"}"#);
    alike(&trees, "after the pick stopped");
    // it goes on waiting until it is committed, skipped or given up
    assert_eq!(every(&trees, &["cherry-pick", "--continue"]), [Some(1); 3]);
    let [direct, served, again] = said(&trees, &["cherry-pick", "--continue"]);
    assert_eq!(again, theirs);
    assert!(as_git(&direct) && as_git(&served), "{direct}{served}");
    assert_eq!(heads(), before);
    // and so does a commit that is not told to be empty
    assert_eq!(every(&trees, &["commit", "-m", "empty"]), [Some(1); 3]);
    let [direct, served, again] = said(&trees, &["commit", "-m", "empty"]);
    assert_eq!(again, theirs);
    assert!(as_git(&direct) && as_git(&served), "{direct}{served}");
    assert_eq!(operation(&trees), r#"{"kind":"cherry-pick"}"#);
    assert_eq!(heads(), before);

    let empty = ["commit", "--allow-empty", "-m", "kept though empty"];
    assert_eq!(every(&trees, &empty), [Some(0); 3]);
    assert_eq!(operation(&trees), "null");
    for tree in TREES {
        let (commit, picked) = (shown(&trees, tree, "HEAD"), shown(&trees, tree, "side"));
        assert_eq!(header(&commit, "author "), header(&picked, "author "));
        let tree_of = |commit: &str| commit.lines().next().unwrap().to_owned();
        assert_eq!(tree_of(&commit), tree_of(&shown(&trees, tree, "HEAD~1")));
    }

    let kept = heads();
    assert_eq!(every(&trees, &["cherry-pick", "side"]), [Some(1); 3]);
    assert_eq!(every(&trees, &["cherry-pick", "--skip"]), [Some(0); 3]);
    assert_eq!(operation(&trees), "null");
    assert_eq!(every(&trees, &["cherry-pick", "side"]), [Some(1); 3]);
    assert_eq!(every(&trees, &["cherry-pick", "--abort"]), [Some(0); 3]);
    assert_eq!(operation(&trees), "null");
    assert_eq!(heads(), kept);
    alike(&trees, "after the pick was given up");
}

/// A revert that leaves the tree as it is ends as git's does: with
/// nothing committed, nothing under way, and the status 1.
#[test]
fn a_revert_that_leaves_nothing_to_commit_ends_as_in_git() {
    let trees = by_another_author();
    trees.write("g.txt", "g\n");
    commit(&trees, "adds g");
    remove(&trees, "g.txt");
    commit(&trees, "takes g away");
    let before: Vec<_> = TREES.iter().map(|tree| head(&trees, tree)).collect();
    // what `adds g` added is gone: reverting it changes nothing
    let revert = ["revert", "--no-edit", "HEAD~1"];
    assert_eq!(every(&trees, &revert), [Some(1); 3]);
    assert_eq!(operation(&trees), "null");
    alike(&trees, "after the revert of nothing");
    let after: Vec<_> = TREES.iter().map(|tree| head(&trees, tree)).collect();
    assert_eq!(after, before);
    let direct = output(&trees.at("direct"), &revert, false);
    let told = String::from_utf8_lossy(&direct.stdout);
    assert!(
        told.contains("nothing to commit, working tree clean"),
        "{told}"
    );
    // of two, the one that changes nothing stops the sequence as in git,
    // and skipped, the other is made
    let both = ["revert", "--no-edit", "HEAD~1", "HEAD"];
    assert_eq!(every(&trees, &both), [Some(1); 3]);
    assert_eq!(every(&trees, &["revert", "--skip"]), [Some(0); 3]);
    assert_eq!(operation(&trees), "null");
    alike(&trees, "after the rest of the sequence");
    for tree in TREES {
        assert!(trees.at(tree).join("g.txt").exists(), "{tree}");
    }
}
