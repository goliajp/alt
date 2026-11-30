//! A file nothing tracks, at the very path a command brings: a command
//! whose meaning is to write the tree over, a hard reset or a restore
//! or a checkout of paths from a commit, writes over it as git does, a
//! submodule that comes there too. A rebase that is given up does not,
//! as git's does not; and what is a directory, or stands where one is
//! needed, gives way to none of them.

use std::path::PathBuf;

use alt_os::temp::TempDir;

use crate::like_git::{alt, files, git, heads, index, ok};

const SUBMODULE: &str = "160000,1111111111111111111111111111111111111111,sub";

/// A git repository and the store imported from it, both on `main`,
/// which has `f`; `with` has `n`, `d/n` and the submodule `sub` too.
/// `topic` changes `f`, then brings the three; `main` changes `f` too.
fn pair() -> (TempDir, PathBuf, PathBuf) {
    let held = alt_os::temp::tempdir().unwrap();
    let (theirs, ours) = (held.path().join("g"), held.path().join("a"));
    std::fs::create_dir(&theirs).unwrap();
    let put = |file: &str, content: &str| {
        std::fs::create_dir_all(theirs.join(file).parent().unwrap()).unwrap();
        std::fs::write(theirs.join(file), content).unwrap();
        ok(git(&theirs, &["add", file]));
    };
    let commit = |message: &str| ok(git(&theirs, &["commit", "-q", "-m", message]));
    let brought = |message: &str| {
        put("n", "n\n");
        put("d/n", "dn\n");
        ok(git(
            &theirs,
            &["update-index", "--add", "--cacheinfo", SUBMODULE],
        ));
        commit(message);
    };
    ok(git(&theirs, &["init", "-q", "-b", "main", "."]));
    put("f", "f\n");
    commit("base");
    ok(git(&theirs, &["switch", "-q", "-c", "with"]));
    brought("with");
    ok(git(&theirs, &["switch", "-q", "-c", "topic", "main"]));
    put("f", "topic\n");
    commit("one");
    brought("two");
    ok(git(&theirs, &["switch", "-q", "main"]));
    put("f", "main\n");
    commit("main");
    ok(git(&theirs, &["switch", "-q", "with"]));
    ok(git(&theirs, &["switch", "-q", "main"]));
    ok(alt(&theirs, &["import", ours.to_str().unwrap()]));
    (held, ours, theirs)
}

fn commands(path: &str) -> [Vec<&str>; 4] {
    [
        vec!["reset", "--hard", "with"],
        vec!["restore", "--source", "with", "--", path],
        vec![
            "restore",
            "--source",
            "with",
            "--staged",
            "--worktree",
            "--",
            path,
        ],
        vec!["checkout", "with", "--", path],
    ]
}

#[test]
fn a_command_that_writes_the_tree_over_writes_over_an_untracked_file_as_git_does() {
    for (path, directory) in [("n", false), ("sub", true)] {
        for command in commands(path) {
            let (_held, ours, theirs) = pair();
            for root in [&ours, &theirs] {
                std::fs::write(root.join(path), "mine\n").unwrap();
            }
            let (a, g) = (alt(&ours, &command), git(&theirs, &command));
            let said = String::from_utf8_lossy(&a.stderr);
            assert_eq!(
                (a.status.code(), g.status.code()),
                (Some(0), Some(0)),
                "{command:?}: {said}"
            );
            assert_eq!(
                index(&ours),
                ok(git(&theirs, &["ls-files", "-s"])),
                "{command:?}"
            );
            assert_eq!(files(&ours), files(&theirs), "{command:?}");
            assert_eq!(heads(&ours), heads(&theirs), "{command:?}");
            let there = [&ours, &theirs].map(|root| root.join(path).is_dir());
            assert_eq!(there, [directory; 2], "{command:?}");
        }
    }
}

/// git removes a directory nothing tracks, with what it holds, for the
/// file that comes there, and a file for the directory a path needs.
/// alt takes away nothing that is not tracked to make room: it refuses,
/// and all is as it was.
#[test]
fn what_is_not_tracked_and_is_not_at_the_very_path_gives_way_to_no_command() {
    for (stands, path) in [("n/x", "n"), ("d", "d/n")] {
        for command in commands(path) {
            let (_held, ours, theirs) = pair();
            for root in [&ours, &theirs] {
                std::fs::create_dir_all(root.join(stands).parent().unwrap()).unwrap();
                std::fs::write(root.join(stands), "mine\n").unwrap();
            }
            let before = (index(&ours), files(&ours), heads(&ours));
            let (a, g) = (alt(&ours, &command), git(&theirs, &command));
            let said = String::from_utf8_lossy(&a.stderr);
            assert_eq!(
                (a.status.code(), g.status.code()),
                (Some(1), Some(0)),
                "{command:?}: {said}"
            );
            let mine = |root: &PathBuf| std::fs::read_to_string(root.join(stands)).ok();
            assert_eq!(mine(&theirs), None, "{command:?}");
            assert_eq!(
                (index(&ours), files(&ours), heads(&ours)),
                before,
                "{command:?}"
            );
            let named = match stands {
                "d" => "'d' is no directory, and 'd/n' is to be beneath it",
                _ => "'n' is a directory holding untracked files",
            };
            assert!(said.contains(named), "{command:?}: {said}");
            assert_eq!(ok(alt(&ours, &["operation", "pending"])), "", "{command:?}");
        }
    }
}

#[test]
fn a_rebase_is_not_given_up_over_an_untracked_file_as_gits_is_not() {
    for path in ["n", "sub"] {
        let (_held, ours, theirs) = pair();
        for (root, run) in [(&ours, alt as fn(&_, &_) -> _), (&theirs, git)] {
            ok(run(root, &["switch", "topic"]));
            let stopped = run(root, &["rebase", "main"]);
            assert_eq!(stopped.status.code(), Some(1), "{stopped:?}");
            std::fs::write(root.join(path), "mine\n").unwrap();
        }
        let (a, g) = (
            alt(&ours, &["rebase", "--abort"]),
            git(&theirs, &["rebase", "--abort"]),
        );
        let (said, by_git) = (
            String::from_utf8_lossy(&a.stderr),
            String::from_utf8_lossy(&g.stderr),
        );
        assert_eq!(
            (a.status.code(), g.status.code()),
            (Some(128), Some(128)),
            "{said}"
        );
        assert!(said.starts_with(&*by_git), "alt: {said}\ngit: {by_git}");
        assert!(
            said.contains("hint: the rebase is still in progress"),
            "{said}"
        );
        for root in [&ours, &theirs] {
            assert_eq!(std::fs::read_to_string(root.join(path)).unwrap(), "mine\n");
            std::fs::remove_file(root.join(path)).unwrap();
        }
        ok(alt(&ours, &["rebase", "--abort"]));
        ok(git(&theirs, &["rebase", "--abort"]));
        assert_eq!(heads(&ours), heads(&theirs), "{path}");
        assert_eq!(files(&ours), files(&theirs), "{path}");
    }
}
