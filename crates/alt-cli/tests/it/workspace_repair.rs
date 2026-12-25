//! `alt workspace repair` beside `git worktree repair`, and `workspace
//! remove` of a tree whose repository was moved: the tree keeps all it
//! has until it is linked again.

use std::path::{Path, PathBuf};

use crate::like_git::{alt, fails, git, ok, told};
use crate::twin::{history, second_tree};

/// Each directory of `old` moved beside where it was, its name ending in
/// `suffix`; the new places in full.
fn moved(old: &[&Path], suffix: &str) -> Vec<PathBuf> {
    old.iter()
        .map(|from| {
            let mut name = from.file_name().unwrap().to_owned();
            name.push(suffix);
            let to = from.with_file_name(name);
            std::fs::rename(from, &to).unwrap();
            std::fs::canonicalize(&to).unwrap()
        })
        .collect()
}

/// What alt and git said, with the names that differ between the two
/// made one: each place of `places` in full, the name of each kind of
/// marker and of what the repository keeps of a tree.
fn alike(said: &str, places: &[(&Path, &str)]) -> String {
    let mut said = said.to_owned();
    for (place, name) in places {
        said = said.replace(place.to_str().unwrap(), name);
    }
    said.replace(".alt", ".git")
}

#[test]
fn a_tree_whose_repository_was_moved_is_kept_and_repaired_as_git_has_it() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    for t in [&tree, &git_tree] {
        std::fs::write(t.join("new"), "new\n").unwrap();
    }
    ok(alt(&tree, &["add", "new"]));
    ok(git(&git_tree, &["add", "new"]));
    let roots = moved(&[pair.alt.as_path(), pair.git.as_path()], ".moved");
    let (root, git_root) = (&roots[0], &roots[1]);
    let (tree, git_tree) = (
        std::fs::canonicalize(&tree).unwrap(),
        std::fs::canonicalize(&git_tree).unwrap(),
    );
    let names = [(tree.as_path(), "<tree>"), (git_tree.as_path(), "<tree>")];
    for force in [&[][..], &["--force"]] {
        let args = [
            &["workspace", "remove"][..],
            force,
            &[tree.to_str().unwrap()],
        ]
        .concat();
        let said = fails(alt(root, &args), 128);
        let args = [
            &["worktree", "remove"][..],
            force,
            &[git_tree.to_str().unwrap()],
        ]
        .concat();
        let git_said = fails(git(git_root, &args), 128);
        assert_eq!(alike(told(&said), &names), alike(&git_said, &names));
        assert_eq!(
            told(&said),
            format!(
                "fatal: validation failed, cannot remove working tree: '{}/.alt' is not a .alt file, error code 7\n",
                tree.display()
            )
        );
    }
    // the tree and all the repository keeps of it are there still
    assert!(root.join(".alt/workspaces/wt/index").is_file());
    assert!(tree.join("new").is_file());
    let listed = ok(alt(root, &["workspace", "list"]));
    assert!(listed.contains("wt\t"), "{listed}");

    let (said, git_said) = (
        alt(root, &["workspace", "repair", tree.to_str().unwrap()]),
        git(
            git_root,
            &["worktree", "repair", git_tree.to_str().unwrap()],
        ),
    );
    let (said, git_said) = (fails(said, 0), fails(git_said, 0));
    assert_eq!(alike(&said, &names), alike(&git_said, &names));
    assert_eq!(
        said,
        format!("repair: .alt file broken: {}\n", tree.display())
    );
    // a second repair finds nothing to set right
    assert_eq!(
        fails(
            alt(root, &["workspace", "repair", tree.to_str().unwrap()]),
            0
        ),
        ""
    );
    assert_eq!(
        ok(alt(&tree, &["status", "-s"])),
        ok(git(&git_tree, &["status", "-s"]))
    );
    assert_eq!(ok(alt(&tree, &["status", "-s"])), "A  new\n");
    ok(alt(root, &["workspace", "remove", "--force", "wt"]));
    assert!(!tree.exists() && !root.join(".alt/workspaces/wt").exists());
}

#[test]
fn a_moved_tree_is_linked_again_where_it_is_named_as_git_links_it() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    let trees = moved(&[tree.as_path(), git_tree.as_path()], "2");
    let (tree, git_tree) = (&trees[0], &trees[1]);
    let root = std::fs::canonicalize(&pair.alt).unwrap();
    // with no tree named, the moved one is not found
    assert_eq!(fails(alt(&root, &["workspace", "repair"]), 0), "");
    assert_eq!(fails(git(&pair.git, &["worktree", "repair"]), 0), "");
    let said = fails(
        alt(&root, &["workspace", "repair", tree.to_str().unwrap()]),
        0,
    );
    let meta = root.join(".alt/workspaces/wt/meta");
    assert_eq!(
        said,
        format!("repair: meta incorrect: {}\n", meta.display())
    );
    let git_said = fails(
        git(
            &pair.git,
            &["worktree", "repair", git_tree.to_str().unwrap()],
        ),
        0,
    );
    assert!(
        git_said.starts_with("repair: gitdir incorrect: "),
        "{git_said}"
    );
    let listed = ok(alt(&root, &["workspace", "list", "--porcelain"]));
    assert!(
        listed.contains(&format!("worktree {}\n", tree.display())),
        "{listed}"
    );
    ok(alt(tree, &["status"]));

    // the repository and the tree both moved: the tree names the place
    // the repository was, and a workspace of its name is kept here
    let moved_both = moved(&[root.as_path(), tree.as_path()], "-b");
    let (root, tree) = (&moved_both[0], &moved_both[1]);
    let said = fails(
        alt(root, &["workspace", "repair", tree.to_str().unwrap()]),
        0,
    );
    let meta = root.join(".alt/workspaces/wt/meta");
    assert_eq!(
        said,
        format!("repair: meta incorrect: {}\n", meta.display())
    );
    ok(alt(tree, &["status"]));
    assert_eq!(fails(alt(tree, &["workspace", "repair"]), 0), "");
}

#[test]
fn repair_with_a_path_only_relinks_the_named_workspace() {
    let pair = history();
    let (selected, _) = second_tree(&pair);
    let unselected = pair.alt.parent().unwrap().join("unselected");
    ok(alt(
        &pair.alt,
        &[
            "workspace",
            "add",
            "unselected",
            unselected.to_str().unwrap(),
        ],
    ));
    let selected_marker = selected.join(".alt");
    let unselected_marker = unselected.join(".alt");
    let selected_before = std::fs::read(&selected_marker).unwrap();
    let unselected_before = std::fs::read(&unselected_marker).unwrap();
    let roots = moved(&[pair.alt.as_path()], ".moved");
    let root = &roots[0];

    fails(
        alt(root, &["workspace", "repair", selected.to_str().unwrap()]),
        0,
    );
    assert_ne!(std::fs::read(&selected_marker).unwrap(), selected_before);
    assert_eq!(
        std::fs::read(&unselected_marker).unwrap(),
        unselected_before
    );
    ok(alt(&selected, &["status"]));

    fails(
        alt(root, &["workspace", "repair", unselected.to_str().unwrap()]),
        0,
    );
    ok(alt(&unselected, &["status"]));
}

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
        std::fs::remove_dir_all(&taken).unwrap();
        ok(alt(&scene, &["clone", "-q", "alt", "other"]));
        let other = scene.join("other");
        ok(alt(&other, &["branch", "x"]));
        let add = ["workspace", "add", named, taken.to_str().unwrap(), "x"];
        ok(alt(&other, &add));
        let taken = std::fs::canonicalize(&taken).unwrap();
        std::fs::write(taken.join("new"), "new\n").unwrap();
        ok(alt(&taken, &["add", "new"]));
        let marker = taken.join(".alt");
        let before = std::fs::read(&marker).unwrap();
        let left = |said: String, repaired: &str, why: &str| {
            let refused = format!("error: .alt file {why}: {}\n", marker.display());
            let (said, mut lines) = (told(&said), [refused.as_str(), repaired]);
            lines.sort_by_key(|line| said.find(line));
            assert_eq!(said, lines.concat());
            assert_eq!(std::fs::read(&marker).unwrap(), before);
            assert_eq!(ok(alt(&taken, &["status", "-s"])), "A  new\n");
            assert_eq!(ok(alt(&other, &["status", "-s"])), "");
        };
        let not_ours = "does not belong to this workspace";
        let of_all = match named {
            "wt" => not_ours,
            _ => "names a different workspace",
        };
        let root = std::fs::canonicalize(&pair.alt).unwrap();
        let repair = |at: &Path| fails(alt(at, &["workspace", "repair"]), 1);
        let one = ["workspace", "repair", taken.to_str().unwrap()];
        left(fails(alt(&root, &one), 1), "", not_ours);
        left(repair(&root), "", of_all);

        // another tree was moved, and the repair runs in it
        let kept = &moved(&[kept.as_path()], "2")[0];
        let meta = root.join(".alt/workspaces/zz/meta");
        let repaired = format!("repair: meta incorrect: {}\n", meta.display());
        left(repair(kept), &repaired, of_all);
        let listed = ok(alt(&root, &["workspace", "list", "--porcelain"]));
        let line = format!("worktree {}\n", kept.display());
        assert!(listed.contains(&line), "{listed}");
        ok(alt(kept, &["status"]));

        // the repository was moved, and the repair runs there
        let root = &moved(&[root.as_path()], ".moved")[0];
        let repaired = format!("repair: .alt file broken: {}\n", kept.display());
        left(repair(root), &repaired, of_all);
        ok(alt(kept, &["status"]));
        left(repair(root), "", of_all);
    }
}

#[test]
fn what_is_no_tree_is_said_and_fails_the_repair_as_git_fails_it() {
    let pair = history();
    second_tree(&pair);
    let scene = std::fs::canonicalize(pair.alt.parent().unwrap()).unwrap();
    std::fs::create_dir(scene.join("plain")).unwrap();
    let (alt_side, git_side) = (&pair.alt, &pair.git);
    let said = fails(alt(alt_side, &["workspace", "repair", "../nope"]), 1);
    let git_said = fails(git(git_side, &["worktree", "repair", "../nope"]), 1);
    assert_eq!(told(&said), git_said);
    assert_eq!(git_said, "error: not a valid path: ../nope\n");
    let said = fails(alt(alt_side, &["workspace", "repair", "../plain"]), 1);
    let git_said = fails(git(git_side, &["worktree", "repair", "../plain"]), 1);
    assert_eq!(told(&said).replace(".alt", ".git"), git_said);
    let plain = scene.join("plain/.alt");
    assert_eq!(
        told(&said),
        format!(
            "error: unable to locate repository; .alt file broken: {}\n",
            plain.display()
        )
    );
    // naming the repository's own root does nothing
    assert_eq!(fails(alt(&pair.alt, &["workspace", "repair", "."]), 0), "");
}

/// The repository was moved and another made where it was, with no
/// workspace of the tree's name and then with one: either way the tree
/// keeps all it has and its workspace stays, as git keeps them, until a
/// repair links it again.
#[test]
fn a_tree_whose_old_repository_place_holds_another_is_kept_as_git_keeps_it() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    for t in [&tree, &git_tree] {
        std::fs::write(t.join("new"), "new\n").unwrap();
    }
    ok(alt(&tree, &["add", "new"]));
    ok(git(&git_tree, &["add", "new"]));
    let roots = moved(&[pair.alt.as_path(), pair.git.as_path()], ".moved");
    let (root, git_root) = (&roots[0], &roots[1]);
    let (tree, git_tree) = (
        std::fs::canonicalize(&tree).unwrap(),
        std::fs::canonicalize(&git_tree).unwrap(),
    );
    let scene = root.parent().unwrap().to_owned();
    ok(alt(&scene, &["clone", "-q", root.to_str().unwrap(), "alt"]));
    ok(git(
        &scene,
        &["clone", "-q", git_root.to_str().unwrap(), "git"],
    ));
    let names = [(tree.as_path(), "<tree>"), (git_tree.as_path(), "<tree>")];
    let refused = |why: String| {
        for force in [&[][..], &["--force"]] {
            let args = [
                &["workspace", "remove"][..],
                force,
                &[tree.to_str().unwrap()],
            ];
            let said = fails(alt(root, &args.concat()), 128);
            let head = "fatal: validation failed, cannot remove working tree: ";
            assert_eq!(told(&said), format!("{head}{why}\n"));
            let args = [
                &["worktree", "remove"][..],
                force,
                &[git_tree.to_str().unwrap()],
            ];
            let git_said = fails(git(git_root, &args.concat()), 128);
            let said = alike(told(&said), &names).replace("workspaces/wt", "worktrees/git.wt");
            assert_eq!(said, alike(&git_said, &names));
        }
        assert!(root.join(".alt/workspaces/wt/index").is_file());
        assert!(tree.join("new").is_file());
        assert!(git_root.join(".git/worktrees/git.wt/index").is_file());
    };
    refused(format!(
        "'{}/.alt' is not a .alt file, error code 7",
        tree.display()
    ));

    // the repository there now has a workspace of the same name
    let other = scene.join("other");
    std::fs::create_dir(&other).unwrap();
    let (at, git_at) = (other.join("alt.wt"), other.join("git.wt"));
    ok(alt(&scene.join("alt"), &["branch", "x"]));
    ok(alt(
        &scene.join("alt"),
        &["workspace", "add", "wt", at.to_str().unwrap(), "x"],
    ));
    ok(git(
        &scene.join("git"),
        &["worktree", "add", "-q", git_at.to_str().unwrap(), "-b", "x"],
    ));
    refused(format!(
        "'{}' does not point back to '.alt/workspaces/wt'",
        tree.display()
    ));

    ok(alt(root, &["workspace", "repair", tree.to_str().unwrap()]));
    ok(git(
        git_root,
        &["worktree", "repair", git_tree.to_str().unwrap()],
    ));
    assert_eq!(
        ok(alt(&tree, &["status", "-s"])),
        ok(git(&git_tree, &["status", "-s"]))
    );
    assert_eq!(ok(alt(&tree, &["status", "-s"])), "A  new\n");
}
