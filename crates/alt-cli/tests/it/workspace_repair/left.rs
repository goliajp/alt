//! The trees a repair leaves as they are, with what it says there is to
//! do, and the workspaces it repairs all the same.

use std::path::Path;
use std::process::Output;

use super::{changed, moved};
use crate::like_git::{alt, fails, git, ok, told};
use crate::twin::{given_to_another, history, second_tree};

/// What a repair says there is to do about a tree that is another's.
pub(super) const LET_GO: &str = "hint: to drop the workspace, run its removal, which refuses this tree and leaves it as it is: alt workspace remove 'wt'\n";
/// The same where the other repository has the tree on record.
const LET_GO_THEIRS: &str =
    "hint: to drop the workspace and leave this tree as it is, run: alt workspace remove 'wt'\n";

/// The path of a workspace was given to a workspace of another
/// repository, of the same name or not: a repair leaves that tree as it
/// is, says so and ends with 1, and sets the other workspaces right.
#[test]
fn a_tree_another_repository_has_now_is_left_and_the_others_are_repaired() {
    for named in ["wt", "theirs"] {
        let pair = history();
        let (taken, _) = second_tree(&pair);
        let scene = std::fs::canonicalize(pair.alt.parent().unwrap()).unwrap();
        // named to come after the taken one where all are repaired
        let kept = scene.join("zz");
        let add = ["workspace", "add", "zz", kept.to_str().unwrap()];
        ok(alt(&pair.alt, &add));
        let other = given_to_another(&pair, &taken, named);
        let taken = std::fs::canonicalize(&taken).unwrap();
        let marker = taken.join(".alt");
        let before = std::fs::read_to_string(&marker).unwrap();
        let left = |ran: Output, repaired: &str, why: &str| {
            assert_eq!(std::fs::read_to_string(&marker).unwrap(), before);
            let said = fails(ran, 1);
            let refused = format!(
                "error: .alt file {why}: {}\n{LET_GO_THEIRS}",
                marker.display()
            );
            let (said, mut lines) = (told(&said), [refused.as_str(), repaired]);
            lines.sort_by_key(|line| said.find(line));
            assert_eq!(said, lines.concat());
            assert_eq!(ok(alt(&taken, &["status", "-s"])), "A  new\n");
            assert_eq!(ok(alt(&other, &["status", "-s"])), "");
        };
        let not_ours = "does not belong to this workspace";
        let of_all = match named {
            "wt" => not_ours,
            _ => "names a different workspace",
        };
        let root = std::fs::canonicalize(&pair.alt).unwrap();
        let repair = |at: &Path| alt(at, &["workspace", "repair"]);
        let one = ["workspace", "repair", taken.to_str().unwrap()];
        left(alt(&root, &one), "", not_ours);
        left(repair(&root), "", of_all);

        // another tree was moved, and is named
        let kept = &moved(&[kept.as_path()], "2")[0];
        let meta = root.join(".alt/workspaces/zz/meta");
        let repaired = format!("repair: meta incorrect: {}\n", meta.display());
        let one = ["workspace", "repair", kept.to_str().unwrap()];
        assert_eq!(fails(alt(&root, &one), 0), repaired);
        let listed = ok(alt(&root, &["workspace", "list", "--porcelain"]));
        let line = format!("worktree {}\n", kept.display());
        assert!(listed.contains(&line), "{listed}");
        ok(alt(kept, &["status"]));

        // the repository was moved, and the repair runs there
        let before = root;
        let root = &moved(&[before.as_path()], ".moved")[0];
        let repaired = format!(
            "repair: .alt file broken: {}\n{}",
            kept.display(),
            changed(kept, Some(&before), root, "zz")
        );
        left(repair(root), &repaired, of_all);
        ok(alt(kept, &["status"]));
        left(repair(root), "", of_all);
    }
}

/// A tree without its `.alt` file gets it again where its path is given,
/// and only there; one that does not read is left until it is moved away.
#[test]
fn a_lost_marker_is_made_again_where_the_tree_is_named() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    let tree = std::fs::canonicalize(&tree).unwrap();
    std::fs::write(tree.join("new"), "new\n").unwrap();
    ok(alt(&tree, &["add", "new"]));
    let marker = tree.join(".alt");
    let whole = std::fs::read(&marker).unwrap();
    let one = ["workspace", "repair", tree.to_str().unwrap()];
    let all = ["workspace", "repair"];
    let command = format!("alt workspace repair '{}'", tree.display());
    let broken = format!(
        "error: unable to locate repository; .alt file broken: {}\n",
        marker.display()
    );
    std::fs::write(&marker, "torn").unwrap();
    for args in [&one[..], &all] {
        let said = fails(alt(&pair.alt, args), 1);
        let next = format!("hint: move that file away, then run: {command}\n");
        assert_eq!(told(&said), format!("{broken}{next}"));
        assert_eq!(std::fs::read(&marker).unwrap(), b"torn");
    }
    std::fs::remove_file(&marker).unwrap();
    // git makes its own again without the path
    std::fs::remove_file(git_tree.join(".git")).unwrap();
    ok(git(&pair.git, &["worktree", "repair"]));
    assert!(git_tree.join(".git").is_file());
    let said = fails(alt(&pair.alt, &all), 1);
    let next = format!("hint: to make the file again, run: {command}\n");
    assert_eq!(told(&said), format!("{broken}{next}"));
    assert!(!marker.exists());
    let said = fails(alt(&pair.alt, &one), 0);
    let root = std::fs::canonicalize(&pair.alt).unwrap();
    let repaired = format!(
        "repair: .alt file broken: {}\n{}",
        tree.display(),
        changed(&tree, None, &root, "wt")
    );
    assert_eq!(said, repaired);
    assert_eq!(std::fs::read(&marker).unwrap(), whole);
    assert_eq!(ok(alt(&tree, &["status", "-s"])), "A  new\n");
}

/// A repository of its own stands where the tree was, git's or alt's: no
/// `.alt` file is made there, the path given or not.
#[test]
fn a_repository_where_the_tree_was_is_left_by_the_repair() {
    for of_git in [true, false] {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let tree = std::fs::canonicalize(&tree).unwrap();
        std::fs::remove_dir_all(&tree).unwrap();
        std::fs::create_dir(&tree).unwrap();
        let why = match of_git {
            true => {
                ok(git(&tree, &["init", "-q", "."]));
                format!("a git repository is in the tree: {}/.git", tree.display())
            }
            false => {
                ok(alt(&tree, &["init", "."]));
                let marker = tree.join(".alt");
                format!(
                    "unable to locate repository; .alt is not a file: {}",
                    marker.display()
                )
            }
        };
        for args in [
            &["workspace", "repair", tree.to_str().unwrap()][..],
            &["workspace", "repair"],
        ] {
            let said = fails(alt(&pair.alt, args), 1);
            assert_eq!(told(&said), format!("error: {why}\n{LET_GO}"));
            assert_eq!(tree.join(".alt").is_dir(), !of_git);
            assert_eq!(tree.join(".alt").exists(), !of_git);
        }
    }
}

/// A tree whose workspace is registered where a `.alt` file does not read
/// is left, and the trees that come after it are repaired.
#[test]
fn a_marker_that_does_not_read_stops_the_repair_of_its_tree_alone() {
    let pair = history();
    let (bad, _) = second_tree(&pair);
    let good = pair.alt.parent().unwrap().join("zz");
    let add = ["workspace", "add", "zz", good.to_str().unwrap()];
    ok(alt(&pair.alt, &add));
    let trees = moved(&[bad.as_path(), good.as_path()], "2");
    let (bad_now, good_now) = (&trees[0], &trees[1]);
    // what is left where the first one was does not read
    std::fs::create_dir(&bad).unwrap();
    let left = std::fs::canonicalize(&bad).unwrap().join(".alt");
    std::fs::write(&left, "torn").unwrap();
    let before = std::fs::read(bad_now.join(".alt")).unwrap();
    let root = std::fs::canonicalize(&pair.alt).unwrap();
    let both = [
        "workspace",
        "repair",
        bad_now.to_str().unwrap(),
        good_now.to_str().unwrap(),
    ];
    let said = fails(alt(&root, &both), 1);
    let meta = root.join(".alt/workspaces/zz/meta");
    let (bad_shown, left_shown) = (bad_now.display(), left.display());
    assert_eq!(
        told(&said),
        format!(
            "error: unreadable .alt file in the tree the workspace is registered at: {left_shown}\n\
             hint: to link '{bad_shown}' in its place, move '{left_shown}' away, then run: alt workspace repair '{bad_shown}'\n\
             repair: meta incorrect: {}\n",
            meta.display()
        )
    );
    assert_eq!(std::fs::read(bad_now.join(".alt")).unwrap(), before);
    ok(alt(good_now, &["status"]));

    // the repository was moved, and every tree it keeps is looked at
    let before = root;
    let root = &moved(&[before.as_path()], ".moved")[0];
    let said = fails(alt(root, &["workspace", "repair"]), 1);
    let repaired = format!(
        "repair: .alt file broken: {}\n{}",
        good_now.display(),
        changed(good_now, Some(&before), root, "zz")
    );
    assert!(told(&said).starts_with("error: "), "{said}");
    assert!(told(&said).ends_with(&repaired), "{said}");
    ok(alt(good_now, &["status"]));

    // what the hint says links the first one
    std::fs::remove_file(&left).unwrap();
    let one = ["workspace", "repair", bad_now.to_str().unwrap()];
    fails(alt(root, &one), 0);
    ok(alt(bad_now, &["status"]));
}
