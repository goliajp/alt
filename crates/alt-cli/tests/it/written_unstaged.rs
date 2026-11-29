//! A command that writes a file with other content than the index names
//! at its path leaves a file that differs from the index: `status` lists
//! it right after, and for as long as it stays that way. Each test writes
//! many files in one command, so that the first of them are older than
//! the moment the command ends at, however coarse the clock.

use std::path::Path;

use crate::scan_daemon::{Stop, daemon_pid, run, write};

const FILES: usize = 200;

fn name(n: usize) -> String {
    format!("dir{}/f{n:03}", n % 4)
}

/// A repository whose second commit changes every file of the first.
fn repo() -> alt_os::temp::TempDir {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    run(root, &["init"], false);
    for content in ["first", "second"] {
        for n in 0..FILES {
            write(root, &name(n), &format!("{content} {n}\n"));
        }
        run(root, &["add", "-A"], false);
        run(root, &["commit", "-m", content], false);
    }
    dir
}

fn edit(root: &Path, with: &str) {
    for n in 0..FILES {
        write(root, &name(n), &format!("{with} {n}\n"));
    }
}

/// The paths `status --json` has in the list `section`.
pub(crate) fn listed(json: &str, section: &str) -> Vec<String> {
    let from = json.find(&format!("\"{section}\":[")).unwrap();
    let list = &json[from..];
    let list = &list[..list.find(']').unwrap()];
    let mut paths: Vec<String> = list
        .split("\"path\":\"")
        .skip(1)
        .map(|rest| rest[..rest.find('"').unwrap()].to_owned())
        .collect();
    paths.sort();
    paths
}

fn all() -> Vec<String> {
    let mut names: Vec<String> = (0..FILES).map(name).collect();
    names.sort();
    names
}

/// Runs `test` without a daemon and with one, which is ended after.
fn both_ways(test: impl Fn(&Path, bool)) {
    for daemon in [false, true] {
        let dir = repo();
        let root = dir.path();
        let _stop = daemon.then(|| {
            run(root, &["status"], true);
            Stop(daemon_pid(root), false)
        });
        test(root, daemon);
    }
}

/// Every file is listed as changed and not staged, now and by a later
/// command, and none as staged unless `staged`.
fn assert_all_changed(root: &Path, daemon: bool, staged: bool, after: &str) {
    for round in 0..2 {
        let json = run(root, &["status", "--json"], daemon);
        let unstaged = listed(&json, "unstaged");
        assert_eq!(unstaged.len(), FILES, "{after}, round {round}: {json}");
        assert_eq!(unstaged, all(), "{after}, round {round}");
        let want = if staged { all() } else { Vec::new() };
        assert_eq!(listed(&json, "staged"), want, "{after}, round {round}");
        // a run of its own reads the snapshot the command left
        let direct = run(root, &["status", "--json"], false);
        assert_eq!(listed(&direct, "unstaged"), all(), "{after}, directly");
    }
}

#[test]
fn changes_a_stash_brings_back_are_listed() {
    for verb in ["pop", "apply"] {
        both_ways(|root, daemon| {
            edit(root, "edited");
            run(root, &["stash"], daemon);
            assert!(run(root, &["status", "--json"], daemon).contains("\"clean\":true"));
            run(root, &["stash", verb], daemon);
            assert_all_changed(root, daemon, false, verb);
        });
    }
}

#[test]
fn changes_a_stash_brings_back_onto_another_branch_are_listed() {
    both_ways(|root, daemon| {
        edit(root, "edited");
        write(root, "new/untracked", "u\n");
        run(root, &["stash", "-u"], daemon);
        run(root, &["switch", "-c", "topic"], daemon);
        run(root, &["stash", "pop"], daemon);
        assert_all_changed(root, daemon, false, "pop on a new branch");
    });
}

#[test]
fn changes_brought_back_beside_what_was_staged_are_listed() {
    both_ways(|root, daemon| {
        edit(root, "staged");
        run(root, &["add", "-A"], daemon);
        edit(root, "edited");
        run(root, &["stash"], daemon);
        run(root, &["stash", "pop", "--index"], daemon);
        assert_all_changed(root, daemon, true, "pop --index");
    });
}

#[test]
fn files_restored_from_another_commit_are_listed() {
    both_ways(|root, daemon| {
        run(root, &["restore", "--source", "HEAD~1", "."], daemon);
        assert_all_changed(root, daemon, false, "restore --source");
    });
}
