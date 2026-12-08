//! A directory that takes names otherwise than the one above it, all of
//! whose files a command takes away before it writes there again. Left
//! empty for a moment, it is not made anew: made anew it would take
//! names as the directory above it does, and no longer as it was asked
//! about before anything was written. Two names that differ in case
//! come there, or one: the command says no and has changed nothing, or
//! each file is there with what is its own; and the directory is marked
//! as it was. So it is where the directory was that of a submodule,
//! which gives way to the names and comes back.

use std::sync::Mutex;

use alt_worktree::control::marked::mark_of;

use super::super::spelt::{Tier, each_tier, spell, tier};
use super::super::stopped::Source;
use super::store::Store;
use crate::like_git::ok;

/// What `d` is before the names come: a directory with `d/old` alone
/// in it, or the directory of a submodule.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Was {
    Directory,
    Submodule,
}

/// `main` has `d/old` alone in `d`, or `d` as a submodule; `come` has
/// neither, and has two names that differ in case there, or one.
fn history(was: Was, two: bool) -> Source {
    let source = Source::new();
    source.git(&["rm", "-q", "a"]);
    match was {
        Was::Directory => source.commit(&[("d/old", "old\n")], "base"),
        Was::Submodule => {
            source.stage("160000", "d", "1111111111111111111111111111111111111111");
            source.commit(&[], "base");
        }
    }
    source.git(&["switch", "-q", "-c", "come"]);
    source.git(&[
        "rm",
        "-q",
        if was == Was::Directory { "d/old" } else { "d" },
    ]);
    match two {
        true => source.commit(&[("d/a", "x\n"), ("d/A", "y\n")], "two"),
        false => source.commit(&[("d/new", "n\n")], "one"),
    }
    source
}

const COMMANDS: &[&[&str]] = &[
    &["switch", "come"],
    &["checkout", "come"],
    &["merge", "come"],
    &["merge", "--no-ff", "come"],
    &["cherry-pick", "come"],
    &["reset", "--hard", "come"],
    &["restore", "--source", "come", "--worktree", "--", "d"],
];

/// The commands a submodule gives way to: a merge, a pick and a restore
/// of one path do not take one away.
const LEAVES: usize = 2;

/// What became of one cell; one that begins with `FAIL` breaks what
/// holds of every cell.
fn met(command: &[&str], was: Was, two: bool) -> String {
    let store = Store::of(history(was, two), "main");
    let outcome = come(&store, command, two);
    if was == Was::Directory || outcome != "done" {
        return outcome;
    }
    // and there again once the submodule has been back
    let back = store.alt(&["switch", "main"]);
    if !back.status.success() {
        return format!("FAIL the submodule did not come back: {back:?}");
    }
    come(&store, command, two)
}

/// What the command that brings the names came to in `store`.
fn come(store: &Store, command: &[&str], two: bool) -> String {
    let dir = store.tree.join("d");
    // the directory of a submodule is not there in every place
    let marked = dir.is_dir().then(|| mark_of(&dir));
    let before = store.seen();
    let out = store.alt(command);
    let code = out.status.code();
    let said = String::from_utf8_lossy(&out.stderr);
    let told = format!("{code:?}: {}", said.lines().next().unwrap_or_default());
    if marked.is_some_and(|marked| mark_of(&dir) != marked) {
        return format!("FAIL the directory is marked otherwise than it was; {told}");
    }
    if store.seen() == before {
        // only two names that are one here are said no to
        let one = two && tier() != Tier::WithinTwo;
        return match (code, one) {
            (Some(code @ (1 | 2 | 128)), true) => format!("refused, {code}"),
            _ => format!("FAIL nothing changed, and it ended with {told}"),
        };
    }
    let holds = |name: &str| std::fs::read_to_string(store.tree.join(spell(name))).ok();
    let whole = match two {
        true => holds("d/a").as_deref() == Some("x\n") && holds("d/A").as_deref() == Some("y\n"),
        false => holds("d/new").as_deref() == Some("n\n"),
    };
    let listed: Vec<String> = store.files().into_iter().map(|(name, _)| name).collect();
    let status = ok(store.alt(&["status", "--porcelain"]));
    let clean = status.is_empty() || command[0] == "restore";
    match (code, whole && clean && holds("d/old").is_none()) {
        (Some(0), true) => "done".to_owned(),
        _ => format!("FAIL the tree lists {listed:?}, {status:?}; it ended with {told}"),
    }
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_directory_left_empty_and_written_in_again_takes_names_as_it_did() {
    let failed = Mutex::new(Vec::new());
    each_tier(|| {
        for (was, commands) in [
            (Was::Directory, COMMANDS),
            (Was::Submodule, &COMMANDS[..LEAVES]),
        ] {
            for (command, two) in commands.iter().flat_map(|c| [(c, true), (c, false)]) {
                let outcome = met(command, was, two);
                let cell = format!(
                    "{}, {} | {:?} | {} | {was:?}, {}",
                    spell("a"),
                    spell("A"),
                    tier(),
                    command.join(" "),
                    if two { "two names" } else { "one name" }
                );
                eprintln!("emptied | {cell} | {outcome}");
                if outcome.starts_with("FAIL") {
                    failed.lock().unwrap().push(format!("{cell} | {outcome}"));
                }
            }
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(
        failed.is_empty(),
        "{} cells:\n{}",
        failed.len(),
        failed.join("\n")
    );
}
