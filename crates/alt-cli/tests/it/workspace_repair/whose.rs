//! Whose a tree is to a repair: each tree it may not take keeps its `.alt`
//! file, and each that is this repository's by all there is is linked.

use std::path::{Path, PathBuf};

use super::left::LET_GO;
use super::{changed, moved};
use crate::like_git::{Pair, alt, fails, ok, told};
use crate::twin::{given_to_another, history, second_tree};

/// The directory both repositories of `pair` are in, in full.
fn scene(pair: &Pair) -> PathBuf {
    std::fs::canonicalize(pair.alt.parent().unwrap()).unwrap()
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A repair of `tree` from `root`, and one of every tree, say `said` and
/// end with 1, and the bytes `kept` of its `.alt` file stay.
fn both_leave(root: &Path, tree: &Path, said: &str) {
    let marker = tree.join(".alt");
    let kept = std::fs::read(&marker).ok();
    for args in [
        &["workspace", "repair", text(tree)][..],
        &["workspace", "repair"],
    ] {
        let ran = alt(root, args);
        assert_eq!(std::fs::read(&marker).ok(), kept, "{args:?}");
        assert_eq!(told(&fails(ran, 1)), said, "{args:?}");
    }
}

#[test]
fn a_copy_of_a_tree_is_left_while_its_workspace_has_the_tree() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let tree = std::fs::canonicalize(&tree).unwrap();
    let copy = scene(&pair).join("copy");
    std::fs::create_dir(&copy).unwrap();
    std::fs::copy(tree.join(".alt"), copy.join(".alt")).unwrap();
    let marker = std::fs::read(tree.join(".alt")).unwrap();
    let ran = alt(&pair.alt, &["workspace", "repair", text(&copy)]);
    assert_eq!(std::fs::read(tree.join(".alt")).unwrap(), marker);
    assert_eq!(std::fs::read(copy.join(".alt")).unwrap(), marker);
    let (tree, copy) = (tree.display(), copy.display());
    assert_eq!(
        told(&fails(ran, 1)),
        format!(
            "error: workspace is still linked to its registered tree: {tree}/.alt\n\
             hint: to link '{copy}' in its place, move '{tree}/.alt' away, then run: alt workspace repair '{copy}'\n"
        )
    );
    let listed = ok(alt(&pair.alt, &["workspace", "list", "--porcelain"]));
    assert!(listed.contains(&format!("worktree {tree}\n")), "{listed}");
}

#[test]
fn two_workspaces_registered_at_one_path_are_told_apart_by_the_marker_alone() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    std::fs::remove_dir_all(&tree).unwrap();
    ok(alt(&pair.alt, &["workspace", "add", "second", text(&tree)]));
    let tree = std::fs::canonicalize(&tree).unwrap();
    let marker = tree.join(".alt");
    let whole = std::fs::read(&marker).unwrap();
    let said = fails(alt(&pair.alt, &["workspace", "repair"]), 1);
    let shown = marker.display();
    assert_eq!(
        told(&said),
        format!("error: .alt file names a different workspace: {shown}\n{LET_GO}")
    );
    assert_eq!(std::fs::read(&marker).unwrap(), whole);

    // without the marker nothing says which of them the tree is
    std::fs::remove_file(&marker).unwrap();
    let one = ["workspace", "repair", text(&tree)];
    let said = fails(alt(&pair.alt, &one), 1);
    let why = format!(
        "error: more than one workspace is registered here: {}\n",
        tree.display()
    );
    let both = "alt workspace remove 'second' or alt workspace remove 'wt'\n";
    assert!(told(&said).starts_with(&why), "{said}");
    assert!(told(&said).ends_with(both), "{said}");
    assert!(!marker.exists());
    fails(alt(&pair.alt, &["workspace", "remove", "wt"]), 128);
    fails(alt(&pair.alt, &one), 0);
    assert_eq!(std::fs::read(&marker).unwrap(), whole);
}

/// The repository and the tree were moved, and where the repository was
/// is another that has no workspace of the name: the tree is linked.
#[test]
fn a_moved_tree_is_linked_where_the_old_place_has_a_repository_without_its_workspace() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let before = std::fs::canonicalize(&pair.alt).unwrap();
    let places = moved(&[before.as_path(), tree.as_path()], ".moved");
    let (root, tree) = (&places[0], &places[1]);
    ok(alt(&scene(&pair), &["clone", "-q", text(root), "alt"]));
    let said = fails(alt(root, &["workspace", "repair", text(tree)]), 0);
    let meta = root.join(".alt/workspaces/wt/meta");
    assert_eq!(
        said,
        format!(
            "repair: meta incorrect: {}\n{}",
            meta.display(),
            changed(tree, Some(&before), root, "wt")
        )
    );
    ok(alt(tree, &["status"]));
}

/// A tree of another repository was moved to where a workspace of the same
/// name was. Where that tree was is a plain directory, the tree of another
/// workspace, or one of a third repository: the repository it names does
/// not have its workspace anywhere else, and the tree is not taken.
#[test]
fn a_tree_moved_here_from_another_repository_is_not_taken() {
    for stands in ["plain", "other workspace", "other repository"] {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let there = scene(&pair).join("there");
        // the workspace of the other repository is made elsewhere, then moved
        let other = given_to_another(&pair, &tree, "wt");
        ok(alt(&other, &["workspace", "remove", "--force", "wt"]));
        let add = ["workspace", "add", "wt", text(&there), "x"];
        ok(alt(&other, &add));
        std::fs::rename(&there, &tree).unwrap();
        std::fs::create_dir(&there).unwrap();
        let third = scene(&pair).join("third");
        std::fs::create_dir(&third).unwrap();
        let named = match stands {
            "plain" => None,
            "other workspace" => Some((&other, "else")),
            _ => Some((&third, "wt")),
        };
        if let Some((root, name)) = named {
            let named = format!("{}\n{name}\n", root.display());
            std::fs::write(there.join(".alt"), named).unwrap();
        }
        let tree = std::fs::canonicalize(&tree).unwrap();
        let marker = std::fs::read(tree.join(".alt")).unwrap();
        both_leave(&pair.alt, &tree, &untold(&tree, &other));
        // and the repository it names links it
        if stands == "plain" {
            fails(alt(&other, &["workspace", "repair", text(&tree)]), 0);
            assert_eq!(std::fs::read(tree.join(".alt")).unwrap(), marker);
            ok(alt(&tree, &["status"]));
        }
    }
}

/// What is said of `tree`, which names the repository at `root`, where it
/// may be that one's and may be this one's.
fn untold(tree: &Path, root: &Path) -> String {
    let (tree, root) = (tree.display(), root.display());
    format!(
        "error: .alt file does not belong to this workspace: {tree}/.alt\n\
         hint: it cannot be told whose tree this is; where it is this repository's, move the repository at '{root}' away, then run: alt workspace repair '{tree}'\n"
    )
}

/// The repository and the tree were moved, and where the repository was
/// is another with a whole workspace of the name: the tree is registered
/// at its old path alone, so nothing here says that it is this one's until
/// the other repository is out of the way.
#[test]
fn a_moved_tree_is_left_where_the_old_place_has_a_repository_with_its_workspace() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let before = std::fs::canonicalize(&pair.alt).unwrap();
    let places = moved(&[before.as_path(), tree.as_path()], ".moved");
    let (root, tree) = (&places[0], &places[1]);
    ok(alt(&scene(&pair), &["clone", "-q", text(root), "alt"]));
    let its_own = scene(&pair).join("its-own");
    ok(alt(&before, &["workspace", "add", "wt", text(&its_own)]));
    let marker = std::fs::read(tree.join(".alt")).unwrap();
    let one = ["workspace", "repair", text(tree)];
    let ran = alt(root, &one);
    assert_eq!(std::fs::read(tree.join(".alt")).unwrap(), marker);
    assert_eq!(told(&fails(ran, 1)), untold(tree, &before));
    // what the hint says links it
    moved(&[before.as_path()], ".away");
    fails(alt(root, &one), 0);
    ok(alt(tree, &["status"]));
}

/// A tree that names a workspace this repository has none of is sent to
/// the repository that has it, though that one does not know where it is.
#[test]
fn a_tree_of_a_workspace_not_kept_here_is_sent_to_its_repository() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let other = given_to_another(&pair, &tree, "theirs");
    ok(alt(&pair.alt, &["workspace", "remove", "wt"]));
    let tree = &moved(&[tree.as_path()], "2")[0];
    let marker = std::fs::read(tree.join(".alt")).unwrap();
    let ran = alt(&pair.alt, &["workspace", "repair", text(tree)]);
    assert_eq!(std::fs::read(tree.join(".alt")).unwrap(), marker);
    assert_eq!(told(&fails(ran, 1)), sent_to(tree, &other));
    fails(alt(&other, &["workspace", "repair", text(tree)]), 0);
    assert_eq!(ok(alt(tree, &["status", "-s"])), "A  new\n");
}

/// What is said of `tree` where the repository at `root` is to repair it.
fn sent_to(tree: &Path, root: &Path) -> String {
    let (tree, root) = (tree.display(), root.display());
    format!(
        "error: .alt file does not belong to this workspace: {tree}/.alt\n\
         hint: repair it from its own repository: alt -C '{root}' workspace repair '{tree}'\n"
    )
}

/// The tree of another repository that keeps it is sent back to that one
/// where nothing is registered here for it.
#[test]
fn a_tree_another_repository_keeps_is_sent_to_that_one() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let far = tree.with_file_name("far");
    let add = ["workspace", "add", "far", text(&far)];
    ok(alt(&pair.alt, &add));
    let other = given_to_another(&pair, &far, "wt");
    ok(alt(&pair.alt, &["workspace", "remove", "far"]));
    let far = std::fs::canonicalize(&far).unwrap();
    let marker = std::fs::read(far.join(".alt")).unwrap();
    let ran = alt(&pair.alt, &["workspace", "repair", text(&far)]);
    assert_eq!(std::fs::read(far.join(".alt")).unwrap(), marker);
    assert_eq!(told(&fails(ran, 1)), sent_to(&far, &other));
}

#[test]
fn a_marker_that_does_not_read_beside_a_git_repository_is_left() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let tree = std::fs::canonicalize(&tree).unwrap();
    std::fs::write(tree.join(".alt"), "torn").unwrap();
    std::fs::create_dir(tree.join(".git")).unwrap();
    let shown = tree.display();
    let broken = "unable to locate repository; .alt file broken";
    both_leave(
        &pair.alt,
        &tree,
        &format!("error: {broken}: {shown}/.alt\n{LET_GO}"),
    );
}

#[test]
fn a_marker_that_is_a_symbolic_link_is_left() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let tree = std::fs::canonicalize(&tree).unwrap();
    let marker = tree.join(".alt");
    let elsewhere = scene(&pair).join("marker");
    std::fs::rename(&marker, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &marker).unwrap();
    let shown = marker.display();
    let why = "unable to locate repository; .alt is not a file";
    both_leave(
        &pair.alt,
        &tree,
        &format!("error: {why}: {shown}\n{LET_GO}"),
    );
    assert_eq!(std::fs::read_link(&marker).unwrap(), elsewhere);
}

/// The repository and the tree are named through a symbolic link: they
/// are the same places, and nothing is written.
#[test]
fn places_named_through_a_symbolic_link_are_right() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let by = scene(&pair).join("by");
    std::os::unix::fs::symlink(scene(&pair), &by).unwrap();
    let meta = pair.alt.join(".alt/workspaces/wt/meta");
    let marker = tree.join(".alt");
    let tree_by = by.join(tree.file_name().unwrap());
    let root_by = by.join(pair.alt.file_name().unwrap());
    std::fs::write(&meta, text(&tree_by)).unwrap();
    let named = format!("{}\nwt\n", root_by.display());
    std::fs::write(&marker, &named).unwrap();
    for args in [
        &["workspace", "repair"][..],
        &["workspace", "repair", text(&tree)],
    ] {
        assert_eq!(fails(alt(&pair.alt, args), 0), "");
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), named);
        assert_eq!(std::fs::read_to_string(&meta).unwrap(), text(&tree_by));
    }
}

/// A file where a directory was, of the repository or of the tree, is as
/// good as nothing there.
#[test]
fn a_file_where_a_place_was_does_not_stop_a_repair() {
    // the tree was at `deep/zz`; a file is there now, or above it
    for above in [false, true] {
        let pair = history();
        let deep = scene(&pair).join("deep");
        std::fs::create_dir(&deep).unwrap();
        let (was, now) = (deep.join("zz"), scene(&pair).join("zz"));
        ok(alt(&pair.alt, &["workspace", "add", "zz", text(&was)]));
        std::fs::rename(&was, &now).unwrap();
        let file = match above {
            true => {
                std::fs::remove_dir(&deep).unwrap();
                &deep
            }
            false => &was,
        };
        std::fs::write(file, "a file\n").unwrap();
        let said = fails(alt(&pair.alt, &["workspace", "repair", text(&now)]), 0);
        assert!(said.starts_with("repair: meta incorrect: "), "{said}");
        ok(alt(&now, &["status"]));
    }
    // the repository the tree names is a file now, or beneath one
    for beneath in [false, true] {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let file = scene(&pair).join("file");
        std::fs::write(&file, "a file\n").unwrap();
        let root = match beneath {
            true => file.join("alt"),
            false => file,
        };
        let named = format!("{}\nwt\n", root.display());
        std::fs::write(tree.join(".alt"), named).unwrap();
        fails(alt(&pair.alt, &["workspace", "repair"]), 0);
        ok(alt(&tree, &["status"]));
    }
}

/// Some trees repaired and some left is a partial outcome, and the first
/// error is the message; none repaired is nothing applied.
#[test]
fn a_repair_that_leaves_some_trees_is_partial_in_json() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let kept = scene(&pair).join("aa");
    ok(alt(&pair.alt, &["workspace", "add", "aa", text(&kept)]));
    let tree = std::fs::canonicalize(&tree).unwrap();
    given_to_another(&pair, &tree, "wt");
    std::fs::write(kept.join(".alt"), "/not/there\naa\n").unwrap();
    let message = format!(
        ".alt file does not belong to this workspace: {}/.alt",
        tree.display()
    );
    for outcome in ["partial", "not_applied"] {
        let said = fails(alt(&pair.alt, &["workspace", "repair", "--json"]), 1);
        let said = alt_json::from_slice::<alt_json::Value>(said.as_bytes()).unwrap();
        assert_eq!(said["error"]["outcome"], outcome, "{said:?}");
        assert_eq!(said["error"]["message"], message.as_str());
    }
}
