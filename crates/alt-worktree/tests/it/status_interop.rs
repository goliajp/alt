//! Cross-check against git: flatten a HEAD tree to the same paths/oids as
//! `git ls-tree -r`, and report a freshly-committed tree as clean status.

use std::path::Path;

use alt_git_codec::{HashAlgo, ObjectId};
use alt_odb::NativeOdb;
use alt_repo::Repository;
use alt_testutil as common;
use alt_worktree::{
    Sig, flatten_tree, index_entries, scan_worktree, status, write_commit, write_tree,
};

/// A controlled little repo: a file, a nested file, an executable.
fn make_small_repo(dir: &Path) {
    common::git(dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("a.txt"), "hello\n").unwrap();
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/b.txt"), "nested\n").unwrap();
    std::fs::write(dir.join("run.sh"), "#!/bin/sh\n").unwrap();
    common::git(dir, &["add", "."]);
    common::git(dir, &["update-index", "--chmod=+x", "run.sh"]);
    common::git(dir, &["commit", "-q", "-m", "init"]);
    common::git(dir, &["checkout", "-q", "."]); // make run.sh executable on disk
}

#[test]
fn flatten_matches_git_ls_tree_and_status_is_clean() {
    let src = alt_os::temp::tempdir().unwrap();
    make_small_repo(src.path());

    let repo = Repository::discover(src.path()).unwrap();
    let algo = HashAlgo::Sha1;
    let alt_root = alt_os::temp::tempdir().unwrap();
    let alt_dir = alt_root.path().join(".alt");
    alt_import::import_git(&repo, &alt_dir, "test/worktree", 1).unwrap();

    let head = repo.rev_parse("HEAD").unwrap().unwrap();
    let tree = repo.read_commit(&head).unwrap().tree().unwrap();

    let odb = NativeOdb::open(&alt_dir).unwrap();
    let flat = flatten_tree(&odb, tree, algo).unwrap();

    // git's own view: "<mode> blob <oid>\t<path>"
    let want = common::git(src.path(), &["ls-tree", "-r", "HEAD"]);
    let ours: String = flat
        .iter()
        .map(|e| format!("{:06o} blob {}\t{}\n", e.mode, e.oid, e.path))
        .collect();
    assert_eq!(ours, want, "flatten must match git ls-tree -r");

    // a freshly-committed tree: HEAD == index == worktree => clean status
    let worktree = scan_worktree(src.path(), algo, &[]).unwrap();
    let index = alt_git_index::Index::open(&src.path().join(".git/index"), algo).unwrap();
    let s = status(&flat, &index_entries(&index), &worktree);
    assert!(
        s.staged.is_empty() && s.unstaged.is_empty() && s.untracked.is_empty(),
        "a clean checkout has no changes, got {s:?}"
    );
}

#[test]
fn write_tree_matches_git_write_tree() {
    let src = alt_os::temp::tempdir().unwrap();
    common::git(src.path(), &["init", "-q", "-b", "main"]);
    std::fs::write(src.path().join("a.txt"), "hello\n").unwrap();
    std::fs::create_dir(src.path().join("sub")).unwrap();
    std::fs::write(src.path().join("sub/b.txt"), "nested\n").unwrap();
    common::git(src.path(), &["add", "."]);
    let git_tree = common::git(src.path(), &["write-tree"]);

    let algo = HashAlgo::Sha1;
    let scan = scan_worktree(src.path(), algo, &[]).unwrap();
    let alt = alt_os::temp::tempdir().unwrap();
    let mut odb = NativeOdb::open(alt.path()).unwrap();
    let tree = write_tree(&mut odb, &scan, algo).unwrap();
    odb.flush().unwrap();
    assert_eq!(tree.to_string(), git_tree.trim(), "vs git write-tree");
}

#[test]
fn a_tree_with_one_name_twice_is_not_written() {
    let algo = HashAlgo::Sha1;
    let dir = alt_os::temp::tempdir().unwrap();
    let mut odb = NativeOdb::open(dir.path()).unwrap();
    let oid = ObjectId::hash_object(algo, alt_git_codec::ObjectKind::Blob, b"");
    let entry = |path: &str| alt_worktree::WorkEntry {
        path: path.into(),
        oid,
        mode: 0o100644,
    };
    // a file and a directory of one name, with a name that sorts between
    let clash = ["d/f", "d/f.txt", "d/f/x", "e"].map(entry);
    let said = write_tree(&mut odb, &clash, algo).unwrap_err().to_string();
    assert_eq!(said, "tree would hold 'd/f' twice");
    let twice = ["a", "a"].map(entry);
    assert!(write_tree(&mut odb, &twice, algo).is_err());
    assert!(write_tree(&mut odb, &["d/f.txt", "d/f-x", "d/g/x"].map(entry), algo).is_ok());
}

#[test]
fn write_commit_matches_git_commit_tree() {
    let src = alt_os::temp::tempdir().unwrap();
    common::git(src.path(), &["init", "-q"]);
    std::fs::write(src.path().join("f"), "x").unwrap();
    common::git(src.path(), &["add", "f"]);
    let tree_hex = common::git(src.path(), &["write-tree"]);
    let tree_hex = tree_hex.trim();

    let out = alt_testutil::git_command()
        .arg("-C")
        .arg(src.path())
        .env("GIT_AUTHOR_NAME", "A")
        .env("GIT_AUTHOR_EMAIL", "a@b")
        .env("GIT_AUTHOR_DATE", "@100 +0000")
        .env("GIT_COMMITTER_NAME", "A")
        .env("GIT_COMMITTER_EMAIL", "a@b")
        .env("GIT_COMMITTER_DATE", "@100 +0000")
        .args(["commit-tree", tree_hex, "-m", "hi"])
        .output()
        .unwrap();
    let git_commit = String::from_utf8(out.stdout).unwrap();

    let algo = HashAlgo::Sha1;
    let tree = ObjectId::from_hex(tree_hex.as_bytes()).unwrap();
    let alt = alt_os::temp::tempdir().unwrap();
    let mut odb = NativeOdb::open(alt.path()).unwrap();
    let sig = Sig {
        name: "A",
        email: "a@b",
        when: 100,
        tz: "+0000",
    };
    let commit = write_commit(&mut odb, tree, &[], &sig, &sig, b"hi\n", algo).unwrap();
    assert_eq!(commit.to_string(), git_commit.trim(), "vs git commit-tree");
}
