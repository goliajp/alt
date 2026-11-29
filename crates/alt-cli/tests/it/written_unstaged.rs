//! A command that writes a file with other content than the index names
//! at its path leaves a file that differs from the index: `status` lists
//! it right after, and for as long as it stays that way. The commands
//! wait for the clock to tick where a file written faster than a tick
//! would have no stat recorded, so that a stat recorded wrongly shows
//! on any file system.

use std::path::Path;

use crate::scan_daemon::{Stop, daemon_pid, run, ticks_apart, write};

const FILES: usize = 24;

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
    ticks_apart();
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

/// A file changed by another process in the tick of the clock a
/// checkout wrote it in, to content of the same length, has the stat the
/// checkout saw: that stat is not recorded, and the change is listed.
/// Where the clock ticks between any two writes, or before a file is
/// written and synced, there is no such file.
#[test]
#[cfg(debug_assertions)]
fn a_file_changed_in_the_tick_it_was_written_in_is_listed() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    let stamped = |name: &str| {
        std::fs::write(root.join(name), "x").unwrap();
        std::fs::metadata(root.join(name))
            .unwrap()
            .modified()
            .unwrap()
    };
    if (0..100).all(|_| stamped("first") != stamped("second")) {
        return;
    }
    run(root, &["init"], false);
    for content in ["one\n", "two\n"] {
        write(root, "f.txt", content);
        write(root, "g.txt", content);
        run(root, &["add", "-A"], false);
        run(root, &["commit", "-m", content.trim()], false);
    }
    let mut reset = crate::alt_command();
    reset
        .current_dir(root)
        .env("ALT_NO_DAEMON", "1")
        .env("ALT_TICKS", "end")
        .env("ALT_REWRITE_WRITTEN", "f.txt")
        .args(["reset", "--hard", "HEAD~1"]);
    let done = reset.output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    if said.contains("no file was written and changed in one tick of the clock") {
        return;
    }
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert_eq!(std::fs::read(root.join("f.txt")).unwrap(), b"#ne\n");
    assert_eq!(std::fs::read(root.join("g.txt")).unwrap(), b"one\n");
    let json = run(root, &["status", "--json"], false);
    assert_eq!(listed(&json, "unstaged"), ["f.txt"], "{json}");
}
