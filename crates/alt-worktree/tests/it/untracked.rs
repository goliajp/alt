//! Untracked files as a scan reports them, against what git reports for
//! the same tree: every file, or a directory with nothing tracked in it
//! as one path.

use std::os::unix::fs::symlink;
use std::path::Path;

use alt_git_codec::{HashAlgo, ObjectId, ObjectKind};
use alt_git_index::{Index, IndexEntry};
use alt_testutil::git;
use alt_worktree::{Clock, ScanOptions, Snapshot, Untracked, scan};

const ALGO: HashAlgo = HashAlgo::Sha1;

const TRACKED: [&str; 4] = [".gitignore", "top.txt", "t/keep.txt", "t/deep/keep.txt"];

fn write(root: &Path, path: &str, content: &str) {
    let abs = root.join(path);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    std::fs::write(abs, content).unwrap();
}

/// A tree with untracked files and directories of every shape.
fn tree(root: &Path) {
    write(root, ".gitignore", "*.log\n/build/\nign/\n");
    write(root, "top.txt", "top\n");
    write(root, "t/keep.txt", "keep\n");
    write(root, "t/deep/keep.txt", "keep\n");

    write(root, "new.txt", "a file beside tracked ones\n");
    write(root, "u1/a.txt", "a\n");
    write(root, "u1/deep/b.txt", "b\n");
    std::fs::create_dir_all(root.join("empty/nested")).unwrap();
    write(root, "onlyign/x.log", "ignored\n");
    write(root, "onlyign/sub/y.log", "ignored\n");
    write(root, "mixed/x.log", "ignored\n");
    write(root, "mixed/deep/er/y.txt", "the one file that counts\n");
    write(root, "t/new.txt", "in a tracked directory\n");
    write(
        root,
        "t/sub/x.txt",
        "in an untracked directory of a tracked one\n",
    );
    write(root, "t/deep/more/z.txt", "deeper\n");
    std::fs::create_dir_all(root.join("t/emptysub")).unwrap();
    write(root, "build/out.o", "ignored by a rooted rule\n");
    write(root, "ign/file", "ignored directory\n");
    write(root, "t/ign/file", "ignored directory, anywhere\n");
    write(root, "selfign/.gitignore", "*\n");
    write(
        root,
        "selfign/file",
        "hidden by the rules of its own directory\n",
    );
    write(root, "partign/.gitignore", "*.tmp\n");
    write(root, "partign/a.tmp", "hidden, but the rules file is not\n");
    write(root, "a.d/file", "sorts before a/\n");
    write(root, "a/file", "sorts after a.d/\n");
    symlink("u1", root.join("lnk")).unwrap();
}

fn index(root: &Path) -> Index {
    let mut paths = TRACKED.to_vec();
    paths.sort();
    let entries = paths
        .iter()
        .map(|path| IndexEntry {
            ctime: (0, 0),
            mtime: (0, 0),
            dev: 0,
            ino: 0,
            mode: 0o100644,
            uid: 0,
            gid: 0,
            size: 0,
            oid: ObjectId::hash_object(
                ALGO,
                ObjectKind::Blob,
                &std::fs::read(root.join(path)).unwrap(),
            ),
            flags: path.len() as u16,
            extended_flags: None,
            path: (*path).into(),
        })
        .collect();
    Index {
        version: 2,
        entries,
        extensions: Vec::new(),
    }
}

fn scanned(root: &Path, untracked: Untracked) -> Vec<String> {
    scanned_within(root, untracked, &[])
}

fn scanned_within(root: &Path, untracked: Untracked, within: &[&[u8]]) -> Vec<String> {
    let mut snapshot = Snapshot::of_index(&index(root), b"id", ALGO, None);
    let options = ScanOptions {
        file_mode: true,
        ignore_case: false,
        precompose: false,
        untracked,
        within,
        clean: None,
        head: None,
        excludes: &[],
        clock: Clock::UNREADABLE,
    };
    let delta = scan(root, &mut snapshot, &options).unwrap();
    assert!(delta.changed.is_empty() && delta.deleted.is_empty());
    delta.untracked.iter().map(|p| p.to_string()).collect()
}

/// What `git status` lists as untracked with `-u<mode>`.
fn git_untracked(root: &Path, mode: &str) -> Vec<String> {
    let out = git(
        root,
        &[
            "-c",
            "core.excludesFile=/dev/null",
            "status",
            "--porcelain",
            &format!("-u{mode}"),
        ],
    );
    out.lines()
        .filter_map(|line| line.strip_prefix("?? "))
        .map(str::to_owned)
        .collect()
}

#[test]
fn untracked_files_and_directories_are_reported_as_git_reports_them() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    tree(root);
    git(root, &[&["add", "--"][..], &TRACKED[..]].concat());

    let normal = scanned(root, Untracked::Normal);
    assert_eq!(normal, git_untracked(root, "normal"));
    assert_eq!(
        normal,
        [
            "a.d/",
            "a/",
            "lnk",
            "mixed/",
            "new.txt",
            "partign/",
            "t/deep/more/",
            "t/new.txt",
            "t/sub/",
            "u1/",
        ]
    );

    let all = scanned(root, Untracked::All);
    assert_eq!(all, git_untracked(root, "all"));
    assert!(all.contains(&"mixed/deep/er/y.txt".to_owned()));
    assert!(all.iter().all(|p| !p.ends_with('/')));

    assert_eq!(scanned(root, Untracked::No), Vec::<String>::new());
    assert_eq!(git_untracked(root, "no"), Vec::<String>::new());
}

#[test]
fn a_scan_limited_to_a_path_inside_a_repository_of_its_own_finds_the_repository() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    tree(root);
    write(root, "emb/.git/HEAD", "ref: refs/heads/main\n");
    write(root, "emb/deep/file.txt", "the other repository's\n");
    write(root, "u1/emb/.git", "gitdir: elsewhere\n");
    write(root, "u1/emb/file.txt", "the other repository's\n");
    for untracked in [Untracked::Normal, Untracked::All] {
        let within = |paths: &[&[u8]]| scanned_within(root, untracked, paths);
        assert_eq!(within(&[b"emb/deep/file.txt"]), ["emb/"]);
        assert_eq!(within(&[b"emb/deep"]), ["emb/"]);
        assert_eq!(within(&[b"emb"]), ["emb/"]);
    }
    let all = |paths: &[&[u8]]| scanned_within(root, Untracked::All, paths);
    assert_eq!(all(&[b"u1/emb/file.txt"]), ["u1/emb/"]);
    assert_eq!(
        all(&[b"u1/emb/file.txt", b"u1/a.txt"]),
        ["u1/a.txt", "u1/emb/"]
    );
}

/// A directory holding an alt repository of its own, or the `.alt` file
/// of a workspace of one, is one untracked path, as one holding a `.git`
/// is for git: even with nothing else in it, and never looked into.
#[test]
fn a_directory_holding_an_alt_repository_of_its_own_is_one_untracked_path() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    tree(root);
    write(root, "store/.alt/HEAD", "ref: refs/heads/main\n");
    write(root, "marked/.alt", "/elsewhere\nwt\n");
    write(root, "marked/deep/file.txt", "the other repository's\n");
    for untracked in [Untracked::Normal, Untracked::All] {
        let found = scanned(root, untracked);
        for one in ["store/", "marked/"] {
            assert!(found.contains(&one.to_owned()), "{untracked:?}: {found:?}");
            let inside = |p: &&String| p.starts_with(one) && p.as_str() != one;
            assert!(
                !found.iter().any(|p| inside(&p)),
                "{untracked:?}: {found:?}"
            );
        }
    }
}

/// A directory a command makes in the tree to ask the file system in is
/// no part of the tree while its note tells of it: a scan by another
/// process passes over it. What has such a name and no note is the
/// tree's, and is reported.
#[test]
fn a_directory_noted_as_made_to_ask_in_is_passed_over_and_one_only_named_so_is_not() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    tree(root);
    std::fs::create_dir(root.join(".alt")).unwrap();
    let theirs = ".alt-asked-0123456789abcdef";
    write(root, &format!("{theirs}/mine"), "mine\n");
    let all = |root: &Path| scanned(root, Untracked::All);
    let before = all(root);
    assert!(before.contains(&format!("{theirs}/mine")), "{before:?}");
    // at the root, in a tracked directory, and in one nothing tracks
    for within in ["", "t", "u1"] {
        let asked =
            alt_worktree::control::asked::Among::note(&root.join(".alt"), &root.join(within))
                .unwrap();
        asked.make().unwrap();
        std::fs::write(asked.dir().join("a"), "").unwrap();
        assert_eq!(all(root), before, "{within}");
        std::fs::remove_file(asked.dir().join("a")).unwrap();
    }
    assert_eq!(all(root), before);
}
