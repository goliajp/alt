//! A directory that takes names otherwise than the one above it, all of
//! whose files a command takes away before it writes there again. Left
//! empty for a moment, it is not made anew: made anew it would take
//! names as the directory above it does, and no longer as it was asked
//! about before anything was written. Two names that differ in case
//! come there, or one: the command says no and has changed nothing, or
//! each file is there with what is its own; and the directory is marked
//! as it was.

use std::sync::Mutex;

use alt_worktree::control::marked::mark_of;

use super::super::spelt::{Tier, each_tier, spell, tier};
use super::super::stopped::Source;
use super::store::Store;
use crate::like_git::ok;

/// `main` has `d/old` alone in `d`; `come` has it no more, and has two
/// names that differ in case there, or one.
fn history(two: bool) -> Source {
    let source = Source::new();
    source.git(&["rm", "-q", "a"]);
    source.commit(&[("d/old", "old\n")], "base");
    source.git(&["switch", "-q", "-c", "come"]);
    source.git(&["rm", "-q", "d/old"]);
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

/// What became of one cell; one that begins with `FAIL` breaks what
/// holds of every cell.
fn met(command: &[&str], two: bool) -> String {
    let store = Store::of(history(two), "main");
    let dir = store.tree.join("d");
    let (marked, before) = (mark_of(&dir), store.seen());
    let out = store.alt(command);
    let code = out.status.code();
    let said = String::from_utf8_lossy(&out.stderr);
    let told = format!("{code:?}: {}", said.lines().next().unwrap_or_default());
    if mark_of(&dir) != marked {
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
        for command in COMMANDS {
            for two in [true, false] {
                let outcome = met(command, two);
                let cell = format!(
                    "{}, {} | {:?} | {} | {}",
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
