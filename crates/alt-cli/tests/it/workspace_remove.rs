//! `alt workspace remove` beside `git worktree remove`: the tree goes with
//! the workspace, work not committed holds it back unless forced, and the
//! branch stays.

use std::path::Path;

use crate::like_git::{Pair, alt, fails, git, ok, told};
use crate::twin::{history, placed, second_tree};

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Both refuse to remove the tree each is asked for, with git's words.
fn both_refuse(pair: &Pair, (tree, git_tree): (&Path, &Path)) {
    let force_less = |tree| ["workspace", "remove", tree];
    let said = fails(alt(&pair.alt, &force_less(text(tree))), 128);
    let git_said = fails(git(&pair.git, &["worktree", "remove", text(git_tree)]), 128);
    assert_eq!(placed(pair, told(&said)), placed(pair, &git_said));
    assert!(
        told(&said).ends_with("contains modified or untracked files, use --force to delete it\n")
    );
    assert!(tree.join(".alt").is_file() && git_tree.join(".git").is_file());
}

/// Commits everything in the tree of each.
fn commit_in(trees: (&Path, &Path), message: &str) {
    ok(alt(trees.0, &["add", "."]));
    ok(alt(trees.0, &["commit", "-m", message]));
    ok(git(trees.1, &["add", "."]));
    ok(git(trees.1, &["commit", "-q", "-m", message]));
}

#[test]
fn a_tree_with_work_not_committed_is_kept_unless_forced() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    let trees = (tree.as_path(), git_tree.as_path());
    let write = |path: &str, content: &str| {
        std::fs::write(tree.join(path), content).unwrap();
        std::fs::write(git_tree.join(path), content).unwrap();
    };
    write("new", "new\n");
    both_refuse(&pair, trees);
    std::fs::remove_file(tree.join("new")).unwrap();
    std::fs::remove_file(git_tree.join("new")).unwrap();
    write("s", "changed\n");
    both_refuse(&pair, trees);
    write("s", "s\n");
    std::fs::remove_file(tree.join("t")).unwrap();
    std::fs::remove_file(git_tree.join("t")).unwrap();
    both_refuse(&pair, trees);
    write("t", "t\n");
    write("staged", "x\n");
    ok(alt(&tree, &["add", "staged"]));
    ok(git(&git_tree, &["add", "staged"]));
    std::fs::remove_file(tree.join("staged")).unwrap();
    std::fs::remove_file(git_tree.join("staged")).unwrap();
    both_refuse(&pair, trees);
    let listed = ok(alt(&pair.alt, &["workspace", "list"]));
    assert!(listed.contains("wt\t"), "{listed}");

    ok(alt(&pair.alt, &["workspace", "remove", "--force", "wt"]));
    ok(git(
        &pair.git,
        &["worktree", "remove", "--force", text(&git_tree)],
    ));
    assert!(!tree.exists() && !git_tree.exists());
    assert!(!pair.alt.join(".alt/workspaces/wt").exists());
    assert_eq!(
        pair.same(&["rev-parse", "side"]),
        pair.same(&["rev-parse", "v1"])
    );
}

#[test]
fn a_clean_tree_goes_by_its_name_or_its_path_and_ignored_files_with_it() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    let trees = (tree.as_path(), git_tree.as_path());
    std::fs::write(tree.join(".gitignore"), "*.log\n").unwrap();
    std::fs::write(git_tree.join(".gitignore"), "*.log\n").unwrap();
    commit_in(trees, "ignore logs");
    std::fs::create_dir(tree.join("out")).unwrap();
    std::fs::create_dir(git_tree.join("out")).unwrap();
    std::fs::write(tree.join("out/x.log"), "x\n").unwrap();
    std::fs::write(git_tree.join("out/x.log"), "x\n").unwrap();
    let side = pair.same(&["rev-parse", "side"]);

    // by its path, from inside the repository and given as it was added
    let said = ok(alt(&pair.alt, &["workspace", "remove", text(&tree)]));
    assert_eq!(said, "Removed workspace 'wt'\n");
    ok(git(&pair.git, &["worktree", "remove", text(&git_tree)]));
    assert!(!tree.exists() && !git_tree.exists());
    assert!(!pair.alt.join(".alt/workspaces/wt").exists());
    assert_eq!(pair.same(&["rev-parse", "side"]), side);
    let listed = ok(alt(&pair.alt, &["workspace", "list"]));
    assert_eq!(listed.lines().count(), 1, "{listed}");

    // by its name
    let add = ["workspace", "add", "again", text(&tree), "side"];
    ok(alt(&pair.alt, &add));
    let said = ok(alt(&pair.alt, &["workspace", "remove", "again"]));
    assert_eq!(said, "Removed workspace 'again'\n");
    assert!(!tree.exists());
    assert_eq!(pair.same(&["rev-parse", "side"]), side);
}

#[test]
fn the_main_tree_and_a_stranger_are_refused_and_a_tree_gone_is_let_go() {
    let pair = history();
    let said = fails(
        alt(&pair.alt, &["workspace", "remove", text(&pair.alt)]),
        128,
    );
    let git_said = fails(
        git(&pair.git, &["worktree", "remove", text(&pair.git)]),
        128,
    );
    assert_eq!(placed(&pair, told(&said)), placed(&pair, &git_said));
    assert!(
        told(&said).ends_with("' is a main working tree\n"),
        "{said}"
    );
    let said = fails(alt(&pair.alt, &["workspace", "remove", "default"]), 128);
    assert_eq!(told(&said), "fatal: 'default' is a main working tree\n");
    let said = fails(alt(&pair.alt, &["workspace", "remove", "nope"]), 128);
    let git_said = fails(git(&pair.git, &["worktree", "remove", "nope"]), 128);
    assert_eq!(told(&said), git_said);

    let (tree, git_tree) = second_tree(&pair);
    std::fs::remove_dir_all(&tree).unwrap();
    std::fs::remove_dir_all(&git_tree).unwrap();
    ok(alt(&pair.alt, &["workspace", "remove", "wt"]));
    ok(git(&pair.git, &["worktree", "remove", text(&git_tree)]));
    let listed = ok(alt(&pair.alt, &["workspace", "list"]));
    assert_eq!(listed.lines().count(), 1, "{listed}");
}

/// A repository of its own in a workspace tree is something not
/// committed there, as one is for git: the tree is kept unless forced.
#[test]
fn a_repository_of_its_own_in_the_tree_keeps_it_unless_forced() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    ok(alt(&tree, &["init", "inner"]));
    ok(git(&git_tree, &["init", "-q", "inner"]));
    both_refuse(&pair, (&tree, &git_tree));
    assert!(tree.join("inner/.alt").is_dir());
    ok(alt(&pair.alt, &["workspace", "remove", "--force", "wt"]));
    assert!(!tree.exists());
}

/// Where the tree of a workspace was, something else stands: a
/// repository of its own, or a tree that names this workspace of a
/// repository somewhere else. Neither is touched, forced or not, and the
/// removal is refused with git's words; the workspace is let go for the
/// first, and kept for the second, to be linked again.
#[test]
fn what_stands_where_the_tree_was_is_never_removed() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    // a repository root that is there, so the marker names another repository
    let elsewhere = tree.with_file_name("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    for (force, stand) in [
        (false, "own"),
        (true, "own"),
        (false, "marked"),
        (true, "marked"),
    ] {
        if !tree.exists() {
            ok(alt(
                &pair.alt,
                &["workspace", "add", "wt", text(&tree), "side"],
            ));
        }
        // where the store says the tree is, and where the store keeps the workspace
        let ws = std::fs::canonicalize(pair.alt.join(".alt/workspaces/wt")).unwrap();
        let at = std::fs::read_to_string(ws.join("meta")).unwrap();
        let at = at.trim();
        std::fs::remove_dir_all(&tree).unwrap();
        std::fs::create_dir(&tree).unwrap();
        std::fs::write(tree.join("s"), "s\n").unwrap();
        let why = match stand {
            "own" => {
                ok(alt(&tree, &["init", "."]));
                ok(alt(&tree, &["add", "s"]));
                ok(alt(&tree, &["commit", "-m", "own"]));
                format!("'{at}/.alt' is not a .alt file")
            }
            _ => {
                let marker = format!("{}\nwt\n", text(&elsewhere));
                std::fs::write(tree.join(".alt"), marker).unwrap();
                format!("'{at}/.alt' is not a .alt file, error code 7")
            }
        };
        let args = match force {
            true => vec!["workspace", "remove", "--force", "wt"],
            false => vec!["workspace", "remove", "wt"],
        };
        let said = fails(alt(&pair.alt, &args), 128);
        let head = "fatal: validation failed, cannot remove working tree: ";
        assert_eq!(told(&said), format!("{head}{why}\n"), "{force} {stand}");
        assert_eq!(std::fs::read_to_string(tree.join("s")).unwrap(), "s\n");
        if stand == "own" {
            assert_eq!(ok(alt(&tree, &["log", "--format=%s"])), "own\n");
        }
        let listed = ok(alt(&pair.alt, &["workspace", "list"]));
        if stand == "own" {
            // the workspace is let go: its name is free and the store keeps nothing of it
            assert!(!pair.alt.join(".alt/workspaces/wt").exists());
            assert_eq!(listed.lines().count(), 1, "{listed}");
            std::fs::remove_dir_all(&tree).unwrap();
            continue;
        }
        assert!(pair.alt.join(".alt/workspaces/wt/index").is_file());
        assert_eq!(listed.lines().count(), 2, "{listed}");
        std::fs::remove_dir_all(&tree).unwrap();
        ok(alt(&pair.alt, &["workspace", "remove", "--force", "wt"]));
    }

    // git refuses with the same words, forced or not, and touches nothing
    std::fs::remove_dir_all(&git_tree).unwrap();
    ok(git(
        git_tree.parent().unwrap(),
        &["init", "-q", text(&git_tree)],
    ));
    for force in [false, true] {
        let mut args = vec!["worktree", "remove"];
        args.extend(force.then_some("--force"));
        args.push(text(&git_tree));
        let git_said = fails(git(&pair.git, &args), 128);
        let head = "fatal: validation failed, cannot remove working tree: ";
        let why = format!(
            "'{}/.git' is not a .git file, error code 10\n",
            text(&git_tree)
        );
        assert_eq!(git_said, format!("{head}{why}"));
        assert!(git_tree.join(".git").is_dir());
    }
}

/// The tree is a workspace of another repository now, of the same name
/// or not: the workspace is let go, and the tree keeps every byte.
#[test]
fn a_tree_another_repository_has_now_is_kept_and_the_workspace_let_go() {
    for (named, force) in [
        ("wt", false),
        ("wt", true),
        ("theirs", false),
        ("theirs", true),
    ] {
        let pair = history();
        let (tree, _) = second_tree(&pair);
        let other = crate::twin::given_to_another(&pair, &tree, named);
        let marker = std::fs::read(tree.join(".alt")).unwrap();
        let mut args = vec!["workspace", "remove"];
        args.extend(force.then_some("--force"));
        args.push("wt");
        let at = std::fs::read_to_string(pair.alt.join(".alt/workspaces/wt/meta")).unwrap();
        let removed = alt(&pair.alt, &args);
        assert_eq!(String::from_utf8_lossy(&removed.stderr), "");
        assert_eq!(
            ok(removed),
            format!(
                "Removed workspace 'wt'; '{}' is another repository's and is left as it is\n",
                at.trim()
            )
        );
        assert_eq!(std::fs::read(tree.join(".alt")).unwrap(), marker);
        assert_eq!(std::fs::read(tree.join("new")).unwrap(), b"new\n");
        assert_eq!(ok(alt(&tree, &["status", "-s"])), "A  new\n");
        let listed = ok(alt(&other, &["workspace", "list"]));
        assert_eq!(listed.lines().count(), 2, "{listed}");
        let listed = ok(alt(&pair.alt, &["workspace", "list"]));
        assert_eq!(listed.lines().count(), 1, "{listed}");
        assert!(!pair.alt.join(".alt/workspaces/wt").exists());
        assert_eq!(fails(alt(&pair.alt, &["workspace", "repair"]), 0), "");
    }
}

#[test]
fn the_tree_left_to_another_repository_is_in_the_json_result() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    crate::twin::given_to_another(&pair, &tree, "wt");
    let at = std::fs::read_to_string(pair.alt.join(".alt/workspaces/wt/meta")).unwrap();
    let removed = |name| {
        let said = ok(alt(&pair.alt, &["workspace", "remove", name, "--json"]));
        alt_json::from_slice::<alt_json::Value>(said.as_bytes()).unwrap()
    };
    let said = removed("wt");
    assert_eq!(said["removed"], "wt");
    assert_eq!(said["left"], at.trim());
    let own = tree.with_file_name("own");
    ok(alt(&pair.alt, &["workspace", "add", "own", text(&own)]));
    let said = removed("own");
    assert_eq!(said["removed"], "own");
    assert!(said.get("left").is_none());
}

/// Run in a tree that was removed under the shell, both fail to read
/// where they are, in the same words; run in the tree itself, both
/// remove it.
#[test]
fn a_removal_run_where_the_tree_was_removed_is_refused_as_git_refuses_it() {
    let pair = history();
    let (tree, git_tree) = second_tree(&pair);
    // the shell stands in the tree, which is removed under it
    let gone = "cd \"$1\" && rm -rf \"$1\" && shift && exec \"$@\"";
    let in_gone = |mut command: alt_os::process::Command, at: &Path, run: &[&str]| {
        let args = [&["-c", gone, "sh", text(at)][..], run].concat();
        command
            .current_dir(&pair.alt)
            .env("ALT_NO_DAEMON", "1")
            .args(args);
        command.output().unwrap()
    };
    let alt_run = [env!("CARGO_BIN_EXE_alt"), "workspace", "remove", "wt"];
    let said = fails(in_gone(crate::alt_at("/bin/sh"), &tree, &alt_run), 128);
    let git_run = ["git", "worktree", "remove", text(&git_tree)];
    let git_said = fails(
        in_gone(alt_testutil::git_at("/bin/sh"), &git_tree, &git_run),
        128,
    );
    let unread = "fatal: Unable to read current working directory: No such file or directory\n";
    assert_eq!((told(&said), git_said.as_str()), (unread, unread));
    // from the repository the workspace whose tree is gone is let go
    ok(alt(&pair.alt, &["workspace", "remove", "wt"]));
    ok(git(&pair.git, &["worktree", "prune"]));

    let (tree, git_tree) = second_tree(&pair);
    ok(alt(&tree, &["workspace", "remove", "wt"]));
    ok(git(&git_tree, &["worktree", "remove", text(&git_tree)]));
    assert!(!tree.exists() && !git_tree.exists());
    let listed = ok(alt(&pair.alt, &["workspace", "list"]));
    assert_eq!(listed.lines().count(), 1, "{listed}");
}
