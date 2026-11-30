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
    let asks = |point: &&str| matches!(*point, "names asked" | "name asked" | "kind asked");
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

/// No name in a tree is kept from the one who works in it: what is
/// there under the name alt once asked the file system in is seen by a
/// scan and staged, at any depth, as any path is.
#[test]
fn a_path_under_the_name_alt_once_asked_in_is_a_path_like_any_other() {
    let dir = alt_os::temp::tempdir().unwrap();
    let repo = dir.path();
    ok(alt(repo, &["init", "."]));
    commit(repo, &["d/x"], "base");
    for theirs in [".alt-names-asked", "d/.alt-names-asked"] {
        std::fs::create_dir(repo.join(theirs)).unwrap();
        std::fs::write(repo.join(theirs).join("p"), "mine\n").unwrap();
    }
    std::fs::write(repo.join("d/sub.alt-names-asked"), "mine\n").unwrap();
    let said = ok(alt(repo, &["status"]));
    assert!(said.contains("\t.alt-names-asked/\n"), "{said}");
    assert!(said.contains("\td/.alt-names-asked/\n"), "{said}");
    let staged = ok(alt(repo, &["add", "d/.alt-names-asked/p"]));
    assert!(staged.contains("staged 1 path(s)"), "{staged}");
    ok(alt(repo, &["add", "-A"]));
    ok(alt(repo, &["commit", "-m", "mine"]));
    let kept = crate::like_git::index(repo);
    let paths = kept.lines().filter_map(|entry| entry.split_once('\t'));
    let paths: Vec<&str> = paths.map(|(_, path)| path).collect();
    let all = [
        ".alt-names-asked/p",
        "d/.alt-names-asked/p",
        "d/sub.alt-names-asked",
        "d/x",
    ];
    assert_eq!(paths, all);
    // and a checkout takes it away and brings it back
    ok(alt(repo, &["switch", "-c", "without", "HEAD~1"]));
    assert!(!repo.join(".alt-names-asked").exists());
    ok(alt(repo, &["switch", "main"]));
    let back = std::fs::read_to_string(repo.join("d/.alt-names-asked/p")).unwrap();
    assert_eq!(back, "mine\n");
}

/// What the file system tells of how a kind of directory takes names
/// is asked once of a command, by whichever of its checks asks first.
#[test]
fn each_kind_of_directory_is_asked_once_by_a_command_how_it_takes_names() {
    let dir = alt_os::temp::tempdir().unwrap();
    let repo = dir.path();
    ok(alt(repo, &["init", "."]));
    // names with letters beyond the plain ones: each may be another's
    commit(
        repo,
        &["\u{e9}1", "\u{fc}2", "d/\u{e9}1", "d/\u{fc}2"],
        "base",
    );
    ok(alt(repo, &["switch", "-c", "other"]));
    std::fs::write(repo.join("\u{fc}2"), "changed\n").unwrap();
    std::fs::write(repo.join("d/\u{fc}2"), "changed\n").unwrap();
    commit(
        repo,
        &["\u{f6}3", "\u{e5}4", "d/\u{f6}3", "d/\u{e5}4"],
        "other",
    );
    ok(alt(repo, &["switch", "main"]));
    let kinds = |command: &[&str]| {
        let list = repo.join(".alt/points");
        let _ = std::fs::remove_file(&list);
        let out = cut(repo, command, &format!("list:{}", list.display()));
        assert_eq!(out.status.code(), Some(0), "{command:?}: {out:?}");
        let points = std::fs::read_to_string(&list).unwrap_or_default();
        points
            .lines()
            .filter(|point| *point == "kind asked")
            .count()
    };
    for command in [
        &["restore", "--source", "other", "--", "."][..],
        &["reset", "--hard"],
        &["checkout", "other", "--", "."],
        &["reset", "--hard"],
        &["reset", "--hard", "other"],
        &["reset", "--hard", "HEAD~1"],
        &["switch", "other"],
        &["switch", "main"],
        &["merge", "--no-ff", "other"],
    ] {
        assert_eq!(kinds(command), 1, "{command:?}");
    }
}

/// A workspace that is being made has no directory of its own to ask
/// in yet: it asks in that of the store, and puts nothing among the
/// workspaces of the store, where whatever is there is a workspace.
#[test]
fn a_workspace_being_made_asks_nowhere_among_the_workspaces() {
    let (dir, trees) = (
        alt_os::temp::tempdir().unwrap(),
        alt_os::temp::tempdir().unwrap(),
    );
    let repo = dir.path();
    ok(alt(repo, &["init", "."]));
    commit(repo, &["a"], "base");
    for name in ["w1", "w2", "w3"] {
        let tree = trees.path().join(name);
        ok(alt(
            repo,
            &["workspace", "add", name, tree.to_str().unwrap()],
        ));
        ok(alt(&tree, &["status"]));
    }
    let among = std::fs::read_dir(repo.join(".alt/workspaces")).unwrap();
    let mut among: Vec<_> = among.map(|entry| entry.unwrap().file_name()).collect();
    among.sort();
    assert_eq!(among, ["w1", "w2", "w3"]);
}
