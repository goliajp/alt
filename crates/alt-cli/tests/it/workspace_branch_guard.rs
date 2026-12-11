//! A branch is checked out in at most one workspace: nothing may move,
//! delete or re-check-out a branch that another workspace holds, because
//! that workspace's index and working tree would silently fall behind its
//! HEAD and its next commit would undo the move.

use std::path::Path;
use std::process::Output;

fn alt(cwd: &Path, args: &[&str]) -> Output {
    crate::alt_command()
        .current_dir(cwd)
        .env("ALT_NO_DAEMON", "1")
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .args(args)
        .output()
        .unwrap()
}

fn ok(o: Output) -> String {
    assert!(
        o.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// Asserts the command failed and returns its stderr.
fn refused(o: Output) -> String {
    assert!(
        !o.status.success(),
        "expected a refusal, got stdout: {}",
        String::from_utf8_lossy(&o.stdout)
    );
    String::from_utf8(o.stderr).unwrap()
}

fn seed(root: &Path) {
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("a.txt"), "a\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "seed"]));
}

fn tip(root: &Path, branch: &str) -> String {
    ok(alt(root, &["rev-parse", branch])).trim().to_owned()
}

#[test]
fn finishing_into_a_branch_checked_out_elsewhere_is_refused() {
    let repo = alt_os::temp::tempdir().unwrap();
    let trees = alt_os::temp::tempdir().unwrap();
    let root = repo.path();
    seed(root);
    ok(alt(root, &["flow", "init"]));
    ok(alt(root, &["switch", "develop"]));
    let develop_before = tip(root, "develop");

    let ws = trees.path().join("ws");
    ok(alt(root, &["workspace", "add", "ws", ws.to_str().unwrap()]));
    ok(alt(&ws, &["flow", "feature", "start", "x"]));
    std::fs::write(ws.join("b.txt"), "b\n").unwrap();
    ok(alt(&ws, &["add", "."]));
    ok(alt(&ws, &["commit", "-m", "work"]));

    let err = refused(alt(&ws, &["flow", "feature", "finish", "x"]));
    assert!(
        err.contains("branch 'develop' is checked out in workspace 'default'"),
        "{err}"
    );
    // nothing moved, so the default workspace is still in step with develop
    assert_eq!(tip(root, "develop"), develop_before);
    assert!(ok(alt(root, &["status"])).contains("nothing to commit"));

    // once the default workspace lets go of develop, the finish goes through
    ok(alt(root, &["switch", "main"]));
    ok(alt(&ws, &["flow", "feature", "finish", "x"]));
    assert_ne!(tip(root, "develop"), develop_before);
}

#[test]
fn a_branch_cannot_be_checked_out_twice_or_deleted_from_elsewhere() {
    let repo = alt_os::temp::tempdir().unwrap();
    let trees = alt_os::temp::tempdir().unwrap();
    let root = repo.path();
    seed(root);
    ok(alt(root, &["branch", "feat"]));
    let ws2 = trees.path().join("ws2");
    ok(alt(
        root,
        &["workspace", "add", "ws2", ws2.to_str().unwrap(), "feat"],
    ));

    // a second workspace on feat, refused before anything lands on disk
    let ws3 = trees.path().join("ws3");
    let err = refused(alt(
        root,
        &["workspace", "add", "ws3", ws3.to_str().unwrap(), "feat"],
    ));
    let at = ws2.canonicalize().unwrap();
    let used = format!(
        "fatal: 'feat' is already used by worktree at '{}'\n",
        at.display()
    );
    assert!(err.contains(&used), "{err}");
    assert!(
        !ws3.join(".alt").exists(),
        "no workspace marker may be left"
    );
    let listed = ok(alt(root, &["workspace", "list"]));
    let mut named = crate::like_git::workspaces(&listed);
    named.sort();
    assert_eq!(named, ["default", "ws2"], "{listed}");

    // the default workspace switching onto it
    let err = refused(alt(root, &["switch", "feat"]));
    assert!(err.contains("checked out in workspace 'ws2'"), "{err}");

    // ws2 deleting the branch the default workspace is on
    let err = refused(alt(&ws2, &["branch", "-d", "main"]));
    let at = root.file_name().unwrap().to_str().unwrap();
    assert!(
        err.starts_with("error: cannot delete branch 'main' used by worktree at '"),
        "{err}"
    );
    assert!(err.contains(&format!("{at}'\n")), "{err}");
    assert!(ok(alt(root, &["branch"])).contains("main"));

    // ws2's own branch still moves freely
    std::fs::write(ws2.join("c.txt"), "c\n").unwrap();
    ok(alt(&ws2, &["add", "."]));
    ok(alt(&ws2, &["commit", "-m", "on feat"]));
}

#[test]
fn workspace_add_without_a_branch_makes_its_own() {
    let repo = alt_os::temp::tempdir().unwrap();
    let trees = alt_os::temp::tempdir().unwrap();
    let root = repo.path();
    seed(root);
    let main = tip(root, "main");

    // said as `git worktree add` says it
    let ws = trees.path().join("side");
    let made = alt(root, &["workspace", "add", "side", ws.to_str().unwrap()]);
    let said = String::from_utf8_lossy(&made.stderr).into_owned();
    assert_eq!(said, "Preparing worktree (new branch 'side')\n");
    let short = ok(alt(root, &["rev-parse", "--short", "main"]));
    let out = ok(made);
    assert_eq!(out, format!("HEAD is now at {} seed\n", short.trim_end()));
    assert_eq!(tip(root, "side"), main, "the new branch starts at HEAD");
    assert_eq!(std::fs::read_to_string(ws.join("a.txt")).unwrap(), "a\n");

    // the branch of that name is there now: a second workspace of the name
    // checks it out, as git takes the branch a tree is named after
    ok(alt(root, &["workspace", "remove", "side"]));
    let again = trees.path().join("again");
    let made = alt(root, &["workspace", "add", "side", again.to_str().unwrap()]);
    let said = String::from_utf8_lossy(&made.stderr).into_owned();
    assert_eq!(said, "Preparing worktree (checking out 'side')\n");
    ok(made);
    assert_eq!(tip(root, "side"), main);
    let head = ok(alt(&again, &["symbolic-ref", "HEAD"]));
    assert_eq!(head, "refs/heads/side\n");

    // and one another workspace has is not taken from it
    let third = trees.path().join("main");
    let err = refused(alt(
        root,
        &["workspace", "add", "main", third.to_str().unwrap()],
    ));
    assert!(
        err.starts_with("Preparing worktree (checking out 'main')\n"),
        "{err}"
    );
    let at = root.canonicalize().unwrap();
    let used = format!(
        "fatal: 'main' is already used by worktree at '{}'\n",
        at.display()
    );
    assert!(err.contains(&used), "{err}");
    assert!(!third.exists());
}

/// A repository with the branches `side`, checked out in the workspace
/// `side`, and `other`.
fn with_a_workspace(dir: &std::path::Path) -> std::path::PathBuf {
    let root = dir.join("repo");
    std::fs::create_dir(&root).unwrap();
    seed(&root);
    ok(alt(&root, &["branch", "side"]));
    ok(alt(&root, &["branch", "other"]));
    let made = dir.join("made");
    ok(alt(
        &root,
        &["workspace", "add", "side", made.to_str().unwrap(), "side"],
    ));
    root
}

/// A workspace that is refused leaves nothing where its tree was to be:
/// no directory is made there, nor any above it, before the workspace
/// is found free to be made.
#[test]
fn a_workspace_that_is_refused_makes_no_directory() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = with_a_workspace(dir.path());
    let deep = dir.path().join("not/yet/there");
    let theirs = dir.path().join("theirs");
    std::fs::create_dir_all(theirs.join(".git")).unwrap();
    let within = root.join("within/it");
    // said to be prepared where git would say so before it refuses: past
    // the commit it is to be at, and past what git has no word for
    for (name, tree, branch, why, prepared) in [
        (
            "side",
            &deep,
            "other",
            "a workspace named 'side' already exists",
            false,
        ),
        (
            "new",
            &deep,
            "side",
            "fatal: 'side' is already used by worktree at '",
            true,
        ),
        ("new", &deep, "absent", "invalid reference: absent", false),
        (
            "new",
            &within,
            "other",
            "must be outside the repository",
            true,
        ),
        ("new", &theirs, "other", "' already exists", true),
    ] {
        let out = alt(
            &root,
            &["workspace", "add", name, tree.to_str().unwrap(), branch],
        );
        let said = refused(out);
        assert!(said.contains(why), "{why}: {said}");
        let preparing = format!("Preparing worktree (checking out '{branch}')\n");
        assert_eq!(said.starts_with(&preparing), prepared, "{why}: {said}");
        assert!(
            !dir.path().join("not").exists() && !root.join("within").exists(),
            "{why}"
        );
        let left: Vec<_> = std::fs::read_dir(&theirs).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "{why}: {left:?}");
        assert!(!root.join(".alt/workspaces/new").exists(), "{why}");
    }
    // and one that is free is made, with the directories above its tree
    ok(alt(
        &root,
        &["workspace", "add", "new", deep.to_str().unwrap(), "other"],
    ));
    assert_eq!(std::fs::read_to_string(deep.join("a.txt")).unwrap(), "a\n");
}

/// Where a directory above the tree of a workspace cannot be made, those
/// made before it are taken away again.
#[test]
fn a_tree_that_cannot_be_made_leaves_no_directory_made_for_it() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = with_a_workspace(dir.path());
    // no file system takes a name so long
    let tree = dir.path().join("not").join("n".repeat(300)).join("there");
    let out = alt(
        &root,
        &["workspace", "add", "new", tree.to_str().unwrap(), "other"],
    );
    assert!(!out.status.success(), "{out:?}");
    assert!(!dir.path().join("not").exists());
    assert!(!root.join(".alt/workspaces/new").exists());
}
