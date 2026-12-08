//! `alt status --no-stat` reads every tracked file, whatever is recorded
//! of its stat: it lists a change that a wrong record hides, and leaves
//! a record that hides it no longer.

use std::path::Path;

use alt_git_codec::HashAlgo;
use alt_worktree::{FileStat, Snapshot};

use crate::scan_daemon::{Stop, daemon_pid, run, write};
use crate::written_unstaged::listed;

/// A repository with a snapshot of its index, and a change to `a.txt`
/// that the snapshot is then made to deny: it says that the file as it
/// is now holds what the index names. No command leaves that behind; a
/// build that recorded the stat of a file it wrote from other content
/// than the index has did.
pub(crate) fn hidden_change() -> alt_os::temp::TempDir {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    run(root, &["init"], false);
    write(root, "a.txt", "committed\n");
    write(root, "sub/b.txt", "b\n");
    run(root, &["add", "-A"], false);
    run(root, &["commit", "-m", "base"], false);
    run(root, &["status"], false);
    write(root, "a.txt", "changed since\n");
    let file = root.join(".alt/index.scan");
    let mut snapshot = Snapshot::load(&file, HashAlgo::Sha1).unwrap();
    let at = snapshot.find(b"a.txt").unwrap();
    let meta = std::fs::symlink_metadata(root.join("a.txt")).unwrap();
    snapshot.set_stat(at, Some(FileStat::of(&meta)));
    snapshot.save(&file).unwrap();
    dir
}

fn changed(root: &Path, args: &[&str], daemon: bool) -> Vec<String> {
    listed(&run(root, args, daemon), "unstaged")
}

const PLAIN: [&str; 2] = ["status", "--json"];
const REREAD: [&str; 3] = ["status", "--no-stat", "--json"];

#[test]
fn a_change_a_wrong_record_hides_is_listed_and_hidden_no_longer() {
    for daemon in [false, true] {
        let dir = hidden_change();
        let root = dir.path();
        let said = run(root, &PLAIN, daemon);
        let _stop = daemon.then(|| Stop(daemon_pid(root), false));
        assert!(
            said.contains("\"clean\":true"),
            "the record hides it: {said}"
        );
        assert_eq!(changed(root, &REREAD, daemon), ["a.txt"], "daemon {daemon}");
        assert_eq!(changed(root, &PLAIN, daemon), ["a.txt"], "daemon {daemon}");
        assert_eq!(changed(root, &PLAIN, !daemon), ["a.txt"], "daemon {daemon}");
        let long = run(root, &["status", "--no-stat"], daemon);
        assert!(long.contains("\tmodified:   a.txt\n"), "{long}");
    }
}

#[test]
fn the_daemon_lists_a_change_another_process_read_again() {
    let dir = hidden_change();
    let root = dir.path();
    // the daemon answers, and holds its answer where it watches the tree
    for _ in 0..2 {
        assert!(run(root, &PLAIN, true).contains("\"clean\":true"));
    }
    let _stop = Stop(daemon_pid(root), false);
    assert_eq!(changed(root, &REREAD, false), ["a.txt"]);
    assert_eq!(changed(root, &PLAIN, true), ["a.txt"]);
    assert_eq!(
        changed(root, &["status", "-uno", "--json"], true),
        ["a.txt"]
    );
}

/// A command that writes files without a scan before it finds the
/// snapshot another process wrote as well, and the answer the daemon
/// held goes with the copy it held.
#[test]
fn the_daemon_lists_it_after_a_command_that_scans_nothing_came_first() {
    let dir = hidden_change();
    let root = dir.path();
    for _ in 0..2 {
        assert!(run(root, &PLAIN, true).contains("\"clean\":true"));
    }
    let _stop = Stop(daemon_pid(root), false);
    write(root, "sub/b.txt", "edited\n");
    assert_eq!(changed(root, &PLAIN, true), ["sub/b.txt"]);
    assert_eq!(changed(root, &REREAD, false), ["a.txt", "sub/b.txt"]);
    run(root, &["restore", "sub/b.txt"], true);
    assert_eq!(changed(root, &PLAIN, true), ["a.txt"]);
}

#[test]
fn a_tree_that_is_as_recorded_reads_the_same() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    run(root, &["init"], false);
    write(root, "a.txt", "committed\n");
    run(root, &["add", "-A"], false);
    run(root, &["commit", "-m", "base"], false);
    assert_eq!(run(root, &REREAD, false), run(root, &PLAIN, false));
    write(root, "a.txt", "edited\n");
    write(root, "new.txt", "n\n");
    assert_eq!(run(root, &REREAD, false), run(root, &PLAIN, false));
    assert_eq!(
        run(root, &["status", "--no-stat", "-uno"], false),
        run(root, &["status", "-uno"], false)
    );
}

/// `alt status` with `args`, made to wait before it keeps what it
/// learned until the file it then makes is removed.
#[cfg(debug_assertions)]
fn held_before_it_keeps(root: &Path, args: &[&str], hold: &Path) -> alt_os::process::Child {
    let mut command = crate::alt_command();
    command
        .current_dir(root)
        .env("ALT_NO_DAEMON", "1")
        .env("ALT_HOLD_AT", format!("snapshot-keep:{}", hold.display()))
        .args(args)
        .stdout(alt_os::process::Stdio::piped())
        .stderr(alt_os::process::Stdio::piped());
    let child = command.spawn().unwrap();
    let began = std::time::Instant::now();
    while !hold.exists() {
        assert!(began.elapsed().as_secs() < 60, "it never came to keep");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    child
}

/// A file the snapshot has no stat of, for a scan to learn one: its
/// content as committed, written anew, and old enough to be recorded.
#[cfg(debug_assertions)]
pub(crate) fn something_to_learn(root: &Path) {
    write(root, "sub/b.txt", "b\n");
    let written = std::fs::metadata(root.join("sub/b.txt")).unwrap();
    let written = written.modified().unwrap();
    let probe = root.join(".alt/probe");
    loop {
        std::fs::write(&probe, "").unwrap();
        if std::fs::metadata(&probe).unwrap().modified().unwrap() > written {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    std::fs::remove_file(probe).unwrap();
}

/// A scan that read the snapshot before the record was taken out of it,
/// and keeps what it learned after, does not put the record back.
#[test]
#[cfg(debug_assertions)]
fn a_scan_under_way_does_not_bring_back_the_record_read_again() {
    let dir = hidden_change();
    let root = dir.path();
    something_to_learn(root);
    let hold = root.join(".alt/held");
    let scan = held_before_it_keeps(root, &PLAIN, &hold);
    assert_eq!(changed(root, &REREAD, false), ["a.txt"]);
    std::fs::remove_file(&hold).unwrap();
    let scanned = scan.wait_with_output().unwrap();
    assert!(scanned.status.success());
    // it read the record, and said what the record made it say
    let said = String::from_utf8(scanned.stdout).unwrap();
    assert!(said.contains("\"clean\":true"), "{said}");
    assert_eq!(changed(root, &PLAIN, false), ["a.txt"]);
    assert_eq!(changed(root, &PLAIN, true), ["a.txt"]);
    let _stop = Stop(daemon_pid(root), false);
}

/// The other way round: a scan kept what it learned while every file
/// was read again. What was read again took nothing over from the
/// record, and is recorded over what the scan kept.
#[test]
#[cfg(debug_assertions)]
fn what_was_read_again_is_recorded_over_what_a_scan_kept_meanwhile() {
    let dir = hidden_change();
    let root = dir.path();
    something_to_learn(root);
    let hold = root.join(".alt/held");
    let reread = held_before_it_keeps(root, &REREAD, &hold);
    let record = root.join(".alt/index.scan");
    let before = std::fs::read(&record).unwrap();
    assert!(run(root, &PLAIN, false).contains("\"clean\":true"));
    assert_ne!(std::fs::read(&record).unwrap(), before);
    std::fs::remove_file(&hold).unwrap();
    let reread = reread.wait_with_output().unwrap();
    assert!(reread.status.success());
    assert_eq!(String::from_utf8(reread.stderr).unwrap(), "");
    let said = String::from_utf8(reread.stdout).unwrap();
    assert_eq!(listed(&said, "unstaged"), ["a.txt"]);
    assert_eq!(changed(root, &PLAIN, false), ["a.txt"]);
}
