//! A directory left in place, empty, takes the other spelling of its
//! name by way of a name of its own, which is noted first. A command
//! killed between the two steps, and one whose second step finds the
//! name taken by somebody, leave the directory under the name on its
//! way: the next command that writes gives it the spelling it was to
//! have before anything else, with all that is in it, or is refused
//! for as long as it cannot. No directory is made anew in its place,
//! which would take names as the one above it does.

use std::path::Path;
use std::process::Output;

use alt_worktree::control::marked::mark_of;

use super::super::spelt::{Tier, each, each_tier, folds_case, in_case, mark, spell, tier};
use super::super::stopped::Source;
use super::Kind;
use super::store::Store;
use crate::casefold_wider::cut;
use crate::like_git::{alt, ok};

const POINT: &str = "respelt:aside";

/// The names `dir` lists, but for the control directory.
fn listed(dir: &Path) -> Vec<String> {
    let names = std::fs::read_dir(dir).unwrap();
    let names = names.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned());
    let mut names: Vec<_> = names.filter(|name| name != ".alt").collect();
    names.sort();
    names
}

/// The name in `dir` of a directory on its way.
fn aside(dir: &Path) -> String {
    let names = listed(dir);
    let on_its_way = |name: &&String| name.starts_with(".alt-respelt-");
    let found = names.iter().find(on_its_way);
    found.unwrap_or_else(|| panic!("{names:?}")).clone()
}

/// Which of the points `switch to` passes in `tree` is the one between
/// the two steps; the tree is back at `main` after.
fn between(tree: &Path, to: &str) -> usize {
    let list = tree.join(".alt/points");
    let whole = cut(tree, &["switch", to], &format!("list:{}", list.display()));
    assert_eq!(whole.status.code(), Some(0), "{whole:?}");
    let points = std::fs::read_to_string(&list).unwrap();
    std::fs::remove_file(&list).unwrap();
    ok(alt(tree, &["switch", "main"]));
    let at = points.lines().position(|point| point == POINT);
    at.unwrap_or_else(|| panic!("{points}")) + 1
}

/// The command that finishes what one cut short left, or one that
/// writes nothing of its own where nothing waits.
fn next(tree: &Path) -> Output {
    let pending = ok(alt(tree, &["operation", "pending"]));
    match pending.lines().last() {
        Some(intent) => {
            let id = intent.split(' ').next().unwrap();
            alt(tree, &["operation", "recover", id])
        }
        None => alt(tree, &["reset"]),
    }
}

/// `main` has `d/old`; `come` has the directory under its other
/// spelling, with two names in it that differ in case.
fn moved() -> Source {
    let source = Source::new();
    source.git(&["rm", "-q", "a"]);
    source.commit(&[("d/old", "old\n")], "base");
    source.git(&["switch", "-q", "-c", "come"]);
    source.git(&["rm", "-q", "d/old"]);
    source.commit(&[("D/a", "x\n"), ("D/A", "y\n")], "moved");
    source
}

/// Whether `D` is there under that spelling alone, marked as `d` was,
/// with each of the two files and what is its own.
fn whole(store: &Store, marked: Option<bool>) {
    let tree = &store.tree;
    assert_eq!(listed(tree), ["D", "c"]);
    assert_eq!(mark_of(&tree.join("D")), marked);
    let holds = |name: &str| std::fs::read_to_string(tree.join(spell(name))).unwrap();
    assert_eq!((holds("D/a"), holds("D/A")), ("x\n".into(), "y\n".into()));
    assert_eq!(ok(alt(tree, &["status", "--porcelain"])), "");
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_directory_left_on_its_way_to_another_spelling_is_given_it_by_the_next_command() {
    each_tier(|| {
        // the directory of the path is marked otherwise than the one it
        // is in; a name in its other form is not brought over the one there
        if tier() != Tier::WithinOne || !in_case() {
            return;
        }
        let store = Store::make(Kind::Directory, "1\n", "main");
        let (tree, dir) = (&store.tree, store.tree.join("d"));
        let at = between(tree, "re");
        assert_eq!(listed(&dir), [spell("a"), "k".to_owned()]);
        let killed = cut(tree, &["switch", "re"], &at.to_string());
        assert_eq!(killed.status.code(), None, "{killed:?}");
        let notes = tree.join(".alt/names-respelt.in");
        assert_eq!(std::fs::read_dir(&notes).unwrap().count(), 1);
        // what somebody puts there meanwhile goes with the directory
        std::fs::write(dir.join(aside(&dir)).join("kept"), "kept\n").unwrap();
        ok(next(tree));
        assert!(!notes.exists(), "{:?}", listed(&dir));
        assert_eq!(listed(&dir), [spell("A"), "k".to_owned()]);
        let kept = dir.join(spell("A")).join("kept");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), "kept\n");
        ok(alt(tree, &["switch", "re"]));
        assert_eq!(listed(&dir), [spell("A"), "k".to_owned()]);
        let held = dir.join(spell("A")).join("x");
        assert_eq!(std::fs::read_to_string(held).unwrap(), "1\n");
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn what_is_finished_after_the_cut_writes_two_names_into_the_directory_that_was_asked() {
    each_tier(|| {
        // the root folds case, and `d` does not: two names are two in it
        if tier() != Tier::WithinTwo || !in_case() {
            return;
        }
        let store = Store::of(moved(), "main");
        let tree = &store.tree;
        let marked = mark_of(&tree.join("d"));
        assert_eq!(marked, Some(false));
        let at = between(tree, "come");
        let killed = cut(tree, &["switch", "come"], &at.to_string());
        assert_eq!(killed.status.code(), None, "{killed:?}");
        assert_eq!(listed(tree), [aside(tree), "c".to_owned()]);
        ok(next(tree));
        assert_eq!(listed(tree), ["D", "c"]);
        assert_eq!(mark_of(&tree.join("D")), marked);
        ok(alt(tree, &["switch", "come"]));
        whole(&store, marked);
    });
}

/// `switch come` in `tree`, held between the two steps until `meanwhile`
/// has been done.
fn held_between(tree: &Path, at: usize, meanwhile: impl FnOnce()) -> Output {
    let waits = tree.join(".alt/waits");
    let mut switch = crate::alt_command();
    switch.current_dir(tree).env("ALT_NO_DAEMON", "1");
    switch.env(
        "ALT_CRASH_POINT",
        format!("wait:{at}:0:{}", waits.display()),
    );
    switch.args(["switch", "come"]);
    switch.stderr(alt_os::process::Stdio::piped());
    let mut switch = switch.spawn().unwrap();
    while !waits.exists() {
        assert_eq!(switch.try_wait().unwrap(), None, "the switch did not wait");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    meanwhile();
    std::fs::remove_file(&waits).unwrap();
    switch.wait_with_output().unwrap()
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_name_taken_between_the_steps_stops_every_command_until_the_directory_has_it() {
    each_tier(|| {
        if tier() != Tier::WithinTwo || !in_case() {
            return;
        }
        // somebody's file at the name, and somebody's directory that holds one
        for file in [true, false] {
            let store = Store::of(moved(), "main");
            let tree = &store.tree;
            let marked = mark_of(&tree.join("d"));
            let (at, theirs) = (between(tree, "come"), tree.join("D"));
            let stopped = held_between(tree, at, || match file {
                true => std::fs::write(&theirs, "theirs\n").unwrap(),
                false => {
                    std::fs::create_dir(&theirs).unwrap();
                    std::fs::write(theirs.join("theirs"), "theirs\n").unwrap();
                }
            });
            let said = String::from_utf8_lossy(&stopped.stderr).into_owned();
            assert!(!stopped.status.success(), "{said}");
            assert!(said.contains("cannot be given that name"), "{said}");
            let before = listed(tree);
            assert_eq!(before, [aside(tree), "D".to_owned(), "c".to_owned()]);
            let refused = next(tree);
            let said = String::from_utf8_lossy(&refused.stderr).into_owned();
            assert_eq!(refused.status.code(), Some(1), "{said}");
            assert!(said.contains("cannot be given that name"), "{said}");
            // nothing was written into what somebody put there
            assert_eq!(listed(tree), before);
            assert!(file || listed(&theirs) == ["theirs"]);
            match file {
                true => std::fs::remove_file(&theirs).unwrap(),
                false => std::fs::remove_dir_all(&theirs).unwrap(),
            }
            ok(next(tree));
            ok(alt(tree, &["switch", "come"]));
            whole(&store, marked);
        }
    });
}

/// Only a directory the command itself left empty takes the spelling of
/// what comes: one somebody made, and marked for themselves, keeps the
/// spelling they gave it, and the file is written in it.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_directory_somebody_made_keeps_the_spelling_it_was_given() {
    each(|| {
        if !cfg!(target_os = "linux") || !in_case() || !folds_case() {
            return;
        }
        let source = Source::new();
        source.git(&["switch", "-q", "-c", "come"]);
        source.commit(&[("D/k", "x\n")], "come");
        let store = Store::of(source, "main");
        let (tree, theirs) = (&store.tree, store.tree.join("d"));
        std::fs::create_dir(&theirs).unwrap();
        mark(&theirs, false);
        ok(alt(tree, &["switch", "come"]));
        assert_eq!(listed(tree), [spell("a"), "c".to_owned(), "d".to_owned()]);
        assert_eq!(mark_of(&theirs), Some(false));
        assert_eq!(std::fs::read_to_string(theirs.join("k")).unwrap(), "x\n");
    });
}
