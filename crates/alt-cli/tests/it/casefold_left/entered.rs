//! The other ways a command comes to write a file of the tree: a step of
//! a rebase that needs no replaying, a file given another spelling, and
//! the tree a task is run in, which is made in a directory of its own.

use super::spelt::{alt, each, folds_case, in_case, one_file, place, read, spell};
use super::stopped::Source;
use crate::casefold::{clean, spelled};
use crate::like_git::{heads, ok};
use std::collections::BTreeMap;

/// A commit that stands on the commit a rebase is at is not replayed:
/// the rebase steps onto it. One that brings `A` beside `a` is refused
/// as it is anywhere, and the rebase goes on without it or is given up.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_rebase_steps_onto_no_commit_that_brings_a_path_beside_another_spelling_of_it() {
    each(|| {
        let source = Source::new();
        source.git(&["switch", "-q", "-c", "both"]);
        source.commit(&[("A", "other\n")], "both");
        source.git(&["switch", "-q", "-c", "work", "main"]);
        source.commit(&[("w", "w\n")], "work");
        let (held, repo) = source.imported("work");
        let both = ok(alt(&repo, &["rev-parse", "both"]));
        // the list of the rebase is the one commit, which stands on `main`
        let editor = held.path().join("editor");
        let todo = format!("#!/bin/sh\nprintf 'pick {}\\n' > \"$1\"\n", both.trim());
        crate::write_program(&editor, &todo);
        let at = heads(&repo);
        let rebase = |args: &[&str]| {
            let mut alt = crate::alt_command();
            alt.current_dir(&repo).env("ALT_NO_DAEMON", "1");
            alt.env("GIT_SEQUENCE_EDITOR", &editor).args(args);
            let out = alt.output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            (out.status.code(), said)
        };
        let (code, said) = rebase(&["rebase", "-i", "main"]);
        assert_eq!(code, Some(1), "{said}");
        assert!(said.contains(&one_file()), "{said}");
        let still = "hint: the rebase is still in progress, and this step of it is yet to be made";
        assert!(said.contains(still), "{said}");
        assert_eq!(read(&repo, "a"), "1\n");
        // it is yet to be made, and is refused again
        let (code, said) = rebase(&["rebase", "--continue"]);
        assert_eq!(code, Some(1), "{said}");
        assert!(said.contains(&one_file()) && said.contains(still), "{said}");
        assert_eq!(read(&repo, "a"), "1\n");
        ok(alt(&repo, &["rebase", "--abort"]));
        assert_eq!(heads(&repo), at);
        clean(&repo, false);
        // passed over, the rebase ends where it stood
        let (code, said) = rebase(&["rebase", "-i", "main"]);
        assert_eq!(code, Some(1), "{said}");
        ok(alt(&repo, &["rebase", "--skip"]));
        assert_eq!(read(&repo, "a"), "1\n");
        assert_eq!(
            ok(alt(&repo, &["rev-parse", "work"])),
            ok(alt(&repo, &["rev-parse", "main"]))
        );
        clean(&repo, false);
    });
}

/// A file is shown under another spelling by a rename the file system
/// makes. Nothing is renamed where the move is refused: the directory
/// lists the file as it did.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_file_is_not_spelled_otherwise_by_a_move_that_is_refused() {
    each(|| {
        use crate::capability_gate::{alt_as, fails_with, write_policy};
        // where case is told apart, a name in its other form is one
        // that exists, and no other spelling to give the file
        if !folds_case() {
            return;
        }
        let (_held, repo) = Source::new().imported("main");
        write_policy(&repo, &format!("agent:* -> path={}\n", spell("a")));
        let listed = spelled(&repo);
        assert!(listed.contains(&spell("a")), "{listed:?}");
        let before = (heads(&repo), crate::like_git::index(&repo));
        let moved = alt_as(&repo, &["mv", &spell("a"), &spell("A")], "bot");
        fails_with(moved, "capability denied");
        assert_eq!(spelled(&repo), listed);
        assert_eq!((heads(&repo), crate::like_git::index(&repo)), before);
        // allowed, it is
        std::fs::remove_file(repo.join(".alt/policy")).unwrap();
        ok(alt(&repo, &["mv", "a", "A"]));
        assert_ne!(crate::like_git::index(&repo), before.1);
    });
}

/// The tree a task runs in is made of the files of a tree in a new
/// directory, each made as a new file: where two of them are one file
/// there, the second is not written over the first, and no tree is made.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn the_tree_of_a_task_is_not_made_where_two_of_its_files_are_one() {
    // of files that are there to be read: of `a` and `A`, made where
    // the two are two files
    each(|| {
        use alt_input::{Context, Environment, InputPlan, Root};
        if !in_case() {
            return;
        }
        let made = alt_os::temp::tempdir().unwrap();
        let source = made.path();
        for (name, content) in [("A", "other\n"), ("a", "1\n")] {
            std::fs::write(source.join(name), content).unwrap();
        }
        let context = Context {
            commands: vec![vec!["true".into()]],
            cwd: ".".into(),
            environment: Environment {
                values: BTreeMap::from([("PATH".into(), "/usr/bin:/bin".into())]),
                complete: true,
            },
            tools: Vec::new(),
            external: Vec::new(),
            validation: alt_json::json!({"outputs":["target"]}),
        };
        let tree = Root::open(source).unwrap();
        let plan = InputPlan {
            source: vec!["A".into(), "a".into()],
            auxiliary: Vec::new(),
            exclusions: Vec::new(),
        };
        let manifest = alt_input::scan(&tree, &tree, plan, context).unwrap();
        let blob = |id: &str, _: u64| {
            let mut files = manifest.entries.iter();
            let of = files.find(|entry| entry.node.content == id).unwrap();
            Ok(std::fs::read(source.join(&of.path)).unwrap())
        };
        let held = alt_os::temp::tempdir_in(place()).unwrap();
        let refused = alt_runner::materialize(held.path(), &manifest, blob).unwrap_err();
        assert!(refused.to_string().contains("exist"), "{refused}");
        // one file, with what the first of the two has
        let left: Vec<_> = std::fs::read_dir(held.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        let first = &manifest.entries[0].path;
        let kept = std::fs::read_to_string(held.path().join(first)).unwrap();
        assert_eq!(kept, std::fs::read_to_string(source.join(first)).unwrap());
    });
}
