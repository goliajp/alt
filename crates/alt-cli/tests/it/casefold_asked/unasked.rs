//! A command that brings paths asks the file system nothing of names
//! where no name it brings is near a name of a path that stays: the
//! questions are counted at the points a build for tests passes when it
//! asks.

use std::path::Path;

use crate::casefold_wider::cut;
use crate::like_git::{alt, ok};

/// How often `command` asked the file system of names: of a volume how
/// it takes them, and of two names whether they are one.
fn asked(repo: &Path, command: &[&str]) -> usize {
    let list = repo.join(".alt/points");
    let _ = std::fs::remove_file(&list);
    let out = cut(repo, command, &format!("list:{}", list.display()));
    assert!(out.status.code().is_some(), "{command:?}: {out:?}");
    let points = std::fs::read_to_string(&list).unwrap_or_default();
    let asks = |point: &&str| matches!(*point, "names asked" | "name asked");
    points.lines().filter(asks).count()
}

fn commit(repo: &Path, files: &[&str], message: &str) {
    for file in files {
        let at = repo.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, format!("{file}\n")).unwrap();
    }
    ok(alt(repo, &["add", "-A"]));
    ok(alt(repo, &["commit", "-m", message]));
}

#[test]
fn no_name_is_asked_about_where_none_that_comes_is_near_one_that_stays() {
    let dir = alt_os::temp::tempdir().unwrap();
    let repo = dir.path();
    ok(alt(repo, &["init", "."]));
    commit(repo, &["a", "d/x", "d/sub/y", "Makefile"], "base");
    ok(alt(repo, &["switch", "-c", "far"]));
    commit(repo, &["b", "d/z", "d/sub/w", "new/a", "d/a"], "far");
    ok(alt(repo, &["switch", "main"]));
    for command in [
        &["switch", "far"][..],
        &["switch", "main"],
        &["merge", "--no-ff", "far"],
        &["reset", "--hard", "HEAD~1"],
        &["cherry-pick", "far"],
        &["reset", "--hard", "HEAD~1"],
        &["restore", "--source", "far", "--", "d/z"],
        &["checkout", "far", "--", "new/a"],
        &["reset", "far"],
        &["add", "-A"],
    ] {
        assert_eq!(asked(repo, command), 0, "{command:?}");
    }
    ok(alt(repo, &["commit", "-m", "what is left of far"]));
    std::fs::write(repo.join("unlike"), "new\n").unwrap();
    assert_eq!(asked(repo, &["add", "unlike"]), 0);
    // a name that differs in case alone from one that stays is near
    // it, and is asked about: the volume it is on, at the least. Where
    // case is folded such a name is the file of the other, and no path
    // to stage
    if !repo.join("MAKEFILE").exists() {
        std::fs::write(repo.join("makefile"), "other\n").unwrap();
        assert!(asked(repo, &["add", "makefile"]) > 0);
    }
}

/// The directory a command asks the file system in is no part of a
/// tree, wherever in the tree it is made: where a directory lies on
/// another volume than the root, the command asks in that directory. A
/// scan passes over it, and nothing in it is staged, as nothing in a
/// control directory is.
#[test]
fn the_directory_a_command_asks_in_is_no_part_of_the_tree_at_any_depth() {
    let dir = alt_os::temp::tempdir().unwrap();
    let repo = dir.path();
    ok(alt(repo, &["init", "."]));
    commit(repo, &["d/x"], "base");
    let left = repo.join("d/.alt-names-asked");
    std::fs::create_dir(&left).unwrap();
    std::fs::write(left.join("p"), "").unwrap();
    let clean = |at: &str| {
        let said = ok(alt(repo, &["status"]));
        assert!(
            said.contains("nothing to commit, working tree clean"),
            "{at}: {said}"
        );
    };
    clean("left there");
    let staged = ok(alt(repo, &["add", "d/.alt-names-asked/p"]));
    assert!(staged.contains("staged 0 path(s)"), "{staged}");
    clean("named");
    ok(alt(repo, &["add", "-A"]));
    clean("all added");
    let index = crate::like_git::index(repo);
    assert!(!index.contains("names-asked"), "{index}");
}
