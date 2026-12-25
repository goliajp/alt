//! What a command refused for the tree at a workspace's place tells to
//! do: each does what it is told to do.

use std::path::{Path, PathBuf};

use super::{AWAY, REFUSES, RUNS, bytes, dropped_and_refused, in_wt, refusal, text, unlinked};
use crate::like_git::{Pair, alt, fails, git, ok, told};
use crate::twin::{given_to_another, history, second_tree};

/// The directory both repositories of `pair` are in.
fn scene(pair: &Pair) -> PathBuf {
    pair.alt.parent().unwrap().to_owned()
}

/// The refusal in `wt` of the repository at `ours` where a git repository
/// is at `tree`, with an `.alt` that is `broken` or none.
fn git_there(ours: &Path, tree: &Path, broken: bool) -> String {
    let shown = tree.display();
    let and = match broken {
        true => format!(" and '{shown}/.alt'"),
        false => String::new(),
    };
    let again = format!(
        "hint: where it is the tree of 'wt' all the same, move '{shown}/.git'{and} away, \
         then run: alt workspace repair '{shown}'\n"
    );
    unlinked(ours, tree, "a git repository is there", &again, REFUSES)
}

/// So is a git repository, with no `.alt` or one that does not read: no
/// tree made for a workspace has a `.git` alone.
#[test]
fn a_git_repository_where_the_tree_was_is_left_as_it_is() {
    for run in RUNS {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        std::fs::remove_dir_all(&tree).unwrap();
        ok(git(&scene(&pair), &["init", "-q", text(&tree)]));
        std::fs::write(tree.join("a"), "theirs\n").unwrap();
        let tree = std::fs::canonicalize(tree).unwrap();
        for (linked, broken) in [(false, false), (true, false), (true, true)] {
            if linked && !broken {
                // a worktree or a submodule has a file there
                std::fs::remove_dir_all(tree.join(".git")).unwrap();
                std::fs::write(tree.join(".git"), "gitdir: /elsewhere\n").unwrap();
            }
            if broken {
                std::fs::write(tree.join(".alt"), "nothing").unwrap();
            }
            let said = git_there(&pair.alt, &tree, broken);
            let before = bytes(&tree);
            for args in [&["reset", "--hard"][..], &["status"], &["log"]] {
                let ran = run(&pair.alt, &in_wt(args));
                assert_eq!(told(&fails(ran, 128)), said, "{args:?}");
            }
            assert_eq!(bytes(&tree), before);
        }
        let before = bytes(&tree);
        dropped_and_refused(&pair.alt);
        assert_eq!(bytes(&tree), before);
    }
}

/// The tree is the workspace's all the same, with a git repository made
/// in it and its `.alt` lost or broken: it is used again once what stands
/// against it is moved away and it is repaired, as told.
#[test]
fn a_tree_with_a_git_repository_made_in_it_is_repaired_as_told() {
    for broken in [false, true] {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let tree = std::fs::canonicalize(tree).unwrap();
        ok(git(&tree, &["init", "-q"]));
        std::fs::write(tree.join("s"), "changed\n").unwrap();
        // with its own `.alt` it is no other's
        let status = in_wt(&["status", "-s"]);
        assert_eq!(ok(alt(&pair.alt, &status)), " M s\n");
        std::fs::remove_file(tree.join(".alt")).unwrap();
        if broken {
            std::fs::write(tree.join(".alt"), "nothing").unwrap();
        }
        let said = fails(alt(&pair.alt, &status), 128);
        assert_eq!(said, git_there(&pair.alt, &tree, broken));
        std::fs::rename(tree.join(".git"), scene(&pair).join("git-away")).unwrap();
        if broken {
            std::fs::rename(tree.join(".alt"), scene(&pair).join("alt-away")).unwrap();
        }
        ok(alt(&pair.alt, &["workspace", "repair", text(&tree)]));
        assert_eq!(ok(alt(&pair.alt, &status)), " M s\n");
    }
}

/// The repository was moved and the tree still names its old place: a
/// repair, as told, has the workspace named as before.
#[test]
fn a_moved_repository_uses_the_tree_once_it_is_repaired() {
    for run in RUNS {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let tree = std::fs::canonicalize(tree).unwrap();
        let before = std::fs::canonicalize(&pair.alt).unwrap();
        let root = before.with_file_name("moved");
        std::fs::rename(&before, &root).unwrap();
        std::fs::write(tree.join("s"), "changed\n").unwrap();
        let said = refusal(&root, &tree, "wt", &before, AWAY);
        for args in [&["status"][..], &["reset", "--hard"]] {
            assert_eq!(told(&fails(run(&root, &in_wt(args)), 128)), said);
        }
        assert_eq!(std::fs::read(tree.join("s")).unwrap(), b"changed\n");
        ok(alt(&root, &["workspace", "repair", text(&tree)]));
        assert_eq!(ok(run(&root, &in_wt(&["status", "-s"]))), " M s\n");
    }
}

/// The other repository is not where the tree says: a removal refuses
/// the tree, which bears the name, until it is moved away, as told.
#[test]
fn a_tree_whose_repository_is_not_there_is_moved_away_before_a_removal() {
    for moved in [false, true] {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let ours = tree.with_file_name("ours");
        if moved {
            std::fs::rename(&tree, &ours).unwrap();
            std::fs::create_dir(&tree).unwrap();
        }
        given_to_another(&pair, &tree, "wt");
        let tree = std::fs::canonicalize(tree).unwrap();
        let other = tree.with_file_name("other");
        std::fs::rename(&other, tree.with_file_name("unplugged")).unwrap();
        let before = bytes(&tree).into_values().collect::<Vec<_>>();
        let ran = match moved {
            true => alt(&ours, &["reset", "--hard"]),
            false => alt(&pair.alt, &in_wt(&["reset", "--hard"])),
        };
        let said = refusal(&pair.alt, &tree, "wt", &other, AWAY);
        assert_eq!(told(&fails(ran, 128)), said);
        fails(alt(&pair.alt, &["workspace", "remove", "wt"]), 128);
        assert!(pair.alt.join(".alt/workspaces/wt").exists());
        let away = tree.with_file_name("away");
        std::fs::rename(&tree, &away).unwrap();
        // from the moved tree of the workspace, where there is one
        let from = if moved { &ours } else { &pair.alt };
        let root = std::fs::canonicalize(&pair.alt).unwrap();
        ok(alt(from, &["-C", text(&root), "workspace", "remove", "wt"]));
        assert!(!pair.alt.join(".alt/workspaces/wt").exists());
        let kept = bytes(&away).into_values().collect::<Vec<_>>();
        assert_eq!(kept, before);
    }
}

/// macOS has a second path to what is on its data volume, which no link
/// is followed for: the repository is the same by either.
#[test]
#[cfg(target_os = "macos")]
fn a_repository_named_by_another_path_to_its_volume_is_the_same() {
    for run in RUNS {
        let scene = crate::scene::Scene::new_in("/private/tmp");
        let (root, tree) = (scene.path().join("repo"), scene.path().join("tree"));
        ok(alt(scene.path(), &["init", text(&root)]));
        std::fs::write(root.join("s"), "s\n").unwrap();
        ok(alt(&root, &["add", "s"]));
        ok(alt(&root, &["commit", "-m", "one"]));
        ok(alt(&root, &["workspace", "add", "wt", text(&tree)]));
        let other = format!("/System/Volumes/Data{}", text(&root));
        let resolved = std::fs::canonicalize(&other).unwrap();
        assert_ne!(resolved, std::fs::canonicalize(&root).unwrap());
        std::fs::write(tree.join(".alt"), format!("{other}\nwt\n")).unwrap();
        std::fs::write(tree.join("s"), "changed\n").unwrap();
        assert_eq!(ok(run(&root, &in_wt(&["status", "-s"]))), " M s\n");
        ok(run(&root, &in_wt(&["reset", "--hard"])));
        assert_eq!(std::fs::read(tree.join("s")).unwrap(), b"s\n");
    }
}
