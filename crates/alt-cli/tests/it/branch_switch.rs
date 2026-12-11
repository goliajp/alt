//! `alt branch` / `alt switch`: create and list branches, materialize the
//! target tree on switch (adding and removing files), refuse to clobber
//! uncommitted work, and export to a git repo git itself accepts.

use std::path::Path;
use std::process::Output;

fn alt(repo: &Path, args: &[&str]) -> Output {
    crate::alt_command()
        .current_dir(repo)
        .env("ALT_NO_DAEMON", "1")
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .args(args)
        .output()
        .unwrap()
}

fn git(repo: &Path, args: &[&str]) -> Output {
    alt_testutil::git_command()
        .arg("-C")
        .arg(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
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

#[test]
fn branch_switch_materializes_tree_and_exports_clean() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    ok(alt(root, &["init", "."]));

    std::fs::write(root.join("a.txt"), "hello\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "first"]));

    // create + list: main is current, feat exists
    ok(alt(root, &["branch", "feat"]));
    let list = ok(alt(root, &["branch"]));
    assert!(list.contains("* main"), "current branch starred: {list}");
    assert!(list.contains("  feat"), "feat listed: {list}");

    // on feat, add a file that main does not have
    ok(alt(root, &["switch", "feat"]));
    std::fs::write(root.join("b.txt"), "world\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "second"]));
    assert!(root.join("b.txt").exists());

    // switch to main: b.txt must vanish, a.txt stays
    let sw = alt(root, &["switch", "main"]);
    assert_eq!(
        String::from_utf8_lossy(&sw.stderr),
        "Switched to branch 'main'\n"
    );
    assert_eq!(ok(sw), "");
    assert!(
        !root.join("b.txt").exists(),
        "feat-only file removed on main"
    );
    assert!(root.join("a.txt").exists(), "shared file kept");
    assert!(
        ok(alt(root, &["status"])).contains("working tree clean"),
        "main is clean after switch"
    );

    // back to feat: b.txt returns
    ok(alt(root, &["switch", "feat"]));
    assert!(root.join("b.txt").exists(), "feat file restored on switch");

    // protection: a staged change the switch would write over blocks it
    std::fs::write(root.join("b.txt"), "dirty\n").unwrap();
    ok(alt(root, &["add", "."]));
    let blocked = alt(root, &["switch", "main"]);
    assert!(!blocked.status.success(), "dirty switch must fail");
    assert!(
        String::from_utf8_lossy(&blocked.stderr).contains("local changes"),
        "stderr: {}",
        String::from_utf8_lossy(&blocked.stderr)
    );

    // -c creates and switches in one step, carrying the staged b.txt over
    let created = alt(root, &["switch", "-c", "feat2"]);
    let told = String::from_utf8_lossy(&created.stderr).into_owned();
    assert_eq!(told, "Switched to a new branch 'feat2'\n");
    // as git: a branch made where HEAD is merges nothing and lists nothing
    assert_eq!(ok(created), "");
    assert!(ok(alt(root, &["branch"])).contains("* feat2"));
    ok(alt(root, &["commit", "-m", "third"])); // commit so the tree is clean

    // delete a non-current branch
    ok(alt(root, &["switch", "main"]));
    ok(alt(root, &["branch", "-D", "feat2"]));
    assert!(!ok(alt(root, &["branch"])).contains("feat2"));
    // deleting the current branch is refused
    assert!(!alt(root, &["branch", "-d", "main"]).status.success());

    // export and let git judge both branches
    let out = alt_os::temp::tempdir().unwrap();
    let target = out.path().join("exported");
    ok(alt(root, &["export", target.to_str().unwrap()]));
    assert!(
        git(&target, &["fsck", "--strict"]).status.success(),
        "exported repo must be git-fsck clean"
    );
    let main_ls = ok(git(&target, &["ls-tree", "-r", "--name-only", "main"]));
    assert!(
        main_ls.contains("a.txt") && !main_ls.contains("b.txt"),
        "main tree: {main_ls}"
    );
    let feat_ls = ok(git(&target, &["ls-tree", "-r", "--name-only", "feat"]));
    assert!(
        feat_ls.contains("a.txt") && feat_ls.contains("b.txt"),
        "feat tree: {feat_ls}"
    );
}

#[test]
fn remote_tracking_branches_delete_with_r_and_undo_back() {
    let dirs: Vec<_> = (0..4).map(|_| alt_os::temp::tempdir().unwrap()).collect();
    let (up, clone, dst, exp) = (
        dirs[0].path(),
        dirs[1].path(),
        dirs[2].path(),
        dirs[3].path(),
    );
    let commit = |args: &[&str]| {
        let o = git(up, args);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    commit(&["init", "-q", "-b", "main"]);
    std::fs::write(up.join("a.txt"), "a\n").unwrap();
    commit(&["add", "."]);
    commit(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@e",
        "commit",
        "-q",
        "-m",
        "c",
    ]);
    let o = alt_testutil::git_command()
        .args(["clone", "-q"])
        .arg(up)
        .arg(clone)
        .output()
        .unwrap();
    assert!(o.status.success());
    ok(alt(clone, &["import", &dst.display().to_string()]));

    let refs = |exp_dir: &Path| {
        let _ = std::fs::remove_dir_all(exp_dir);
        ok(alt(dst, &["export", &exp_dir.display().to_string()]));
        String::from_utf8(git(exp_dir, &["show-ref"]).stdout).unwrap()
    };
    assert!(refs(&exp.join("1")).contains("refs/remotes/origin/main"));

    // without -r the name is a local branch, which does not exist
    assert!(!alt(dst, &["branch", "-d", "origin/main"]).status.success());
    ok(alt(dst, &["branch", "-d", "origin/main", "-r"]));
    let after = refs(&exp.join("2"));
    assert!(!after.contains("refs/remotes/origin/main"), "{after}");
    assert!(after.contains("refs/heads/main"), "{after}");
    assert!(
        !alt(dst, &["branch", "-d", "origin/main", "-r"])
            .status
            .success()
    );

    ok(alt(dst, &["undo"]));
    assert!(refs(&exp.join("3")).contains("refs/remotes/origin/main"));
}
