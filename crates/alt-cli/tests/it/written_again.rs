//! A checkout that changes an attribute file writes again the files it
//! leaves at their blob and now has stored another way, so that the tree
//! is the one a checkout of the commit makes: `status` calls it clean and
//! the commands that are refused over a change go on. What was recorded
//! of a file stored as before stands, and a file that holds a change of
//! the user's is left as it is.

use std::path::Path;

use crate::scan_cache::recorded;
use crate::scan_daemon::{Stop, daemon_pid, output, run, ticks_apart, write};
use crate::written_unstaged::listed;

const TEXT: [(&str, &str); 3] = [("a.txt", "a"), ("kept.txt", "k"), ("sub/deep.txt", "d")];

/// `main` without an attribute file; `crlf` with one at the root and
/// `deep` with one in `sub`, each of one more commit that changes no
/// other file `main` has.
pub(crate) fn branched() -> alt_os::temp::TempDir {
    ticks_apart();
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    run(root, &["init"], false);
    for (path, body) in TEXT {
        write(root, path, &format!("{body}\n"));
    }
    write(root, "data.bin", "b\n");
    run(root, &["add", "-A"], false);
    run(root, &["commit", "-m", "base"], false);
    let ends = [
        ("crlf", ".gitattributes", "*.txt text eol=crlf\n"),
        ("deep", "sub/.gitattributes", "* text eol=crlf\n"),
    ];
    for (branch, file, rules) in ends {
        run(root, &["switch", "-c", branch], false);
        write(root, file, rules);
        run(root, &["add", "-A"], false);
        run(root, &["commit", "-m", branch], false);
        run(root, &["switch", "main"], false);
    }
    dir
}

/// Has each text file end its lines with `ends`, CRLF or LF by path.
pub(crate) fn assert_ends(root: &Path, crlf: &[&str], at: &str) {
    for (path, body) in TEXT {
        let end = if crlf.contains(&path) { "\r\n" } else { "\n" };
        let held = std::fs::read_to_string(root.join(path)).unwrap();
        assert_eq!(held, format!("{body}{end}"), "{path} {at}");
    }
    let held = std::fs::read_to_string(root.join("data.bin")).unwrap();
    assert_eq!(held, "b\n", "data.bin {at}");
}

/// Has `status` call the tree clean, by what it recorded and without.
pub(crate) fn assert_clean(root: &Path, daemon: bool, at: &str) {
    for args in [
        &["status", "--json"][..],
        &["status", "--no-stat", "--json"],
    ] {
        let json = run(root, args, daemon);
        assert!(json.contains("\"clean\":true"), "{args:?} {at}: {json}");
    }
}

pub(crate) fn both_ways(test: impl Fn(&Path, bool)) {
    for daemon in [false, true] {
        let dir = branched();
        let _stop = daemon.then(|| {
            run(dir.path(), &["status"], true);
            Stop(daemon_pid(dir.path()), false)
        });
        test(dir.path(), daemon);
    }
}

const ALL: [&str; 3] = ["a.txt", "kept.txt", "sub/deep.txt"];

#[test]
fn a_switch_writes_the_files_as_the_attribute_file_that_comes_asks() {
    both_ways(|root, daemon| {
        run(root, &["switch", "crlf"], daemon);
        assert_ends(root, &ALL, "on crlf");
        assert_clean(root, daemon, "on crlf");
        run(root, &["switch", "deep"], daemon);
        assert_ends(root, &["sub/deep.txt"], "on deep");
        assert_clean(root, daemon, "on deep");
        run(root, &["switch", "main"], daemon);
        assert_ends(root, &[], "on main");
        assert_clean(root, daemon, "on main");
    });
}

#[test]
fn a_hard_reset_across_an_attribute_file_refuses_nothing_that_follows() {
    both_ways(|root, daemon| {
        run(root, &["switch", "crlf"], daemon);
        run(root, &["reset", "--hard", "main"], daemon);
        assert_ends(root, &[], "reset to main");
        assert_clean(root, daemon, "reset to main");
        // each is refused over a file that differs from the index
        run(root, &["cherry-pick", "deep"], daemon);
        assert_ends(root, &["sub/deep.txt"], "deep picked");
        assert_clean(root, daemon, "deep picked");
        run(root, &["rebase", "main"], daemon);
        assert_clean(root, daemon, "rebased");
        run(root, &["reset", "--hard", "HEAD~1"], daemon);
        assert_ends(root, &[], "the pick taken back");
        run(root, &["flow", "init"], daemon);
        run(root, &["flow", "feature", "start", "ends"], daemon);
        assert_clean(root, daemon, "feature started");
    });
}

#[test]
fn a_merge_and_the_branches_of_a_flow_bring_the_attribute_file_and_a_clean_tree() {
    both_ways(|root, daemon| {
        write(root, "other", "o\n");
        run(root, &["add", "-A"], daemon);
        run(root, &["commit", "-m", "beside"], daemon);
        run(root, &["flow", "init"], daemon);
        run(root, &["flow", "feature", "start", "ends"], daemon);
        run(root, &["merge", "crlf"], daemon);
        assert_ends(root, &ALL, "merged");
        assert_clean(root, daemon, "merged");
        run(root, &["flow", "feature", "finish", "ends"], daemon);
        assert_ends(root, &ALL, "finished");
        assert_clean(root, daemon, "finished");
        run(root, &["switch", "main"], daemon);
        assert_ends(root, &[], "on main");
        assert_clean(root, daemon, "on main");
        // a feature starts where the finished one was merged
        run(root, &["flow", "feature", "start", "more"], daemon);
        assert_ends(root, &ALL, "started");
        assert_clean(root, daemon, "started");
    });
}

#[test]
fn a_file_that_holds_a_change_is_left_and_listed() {
    both_ways(|root, daemon| {
        write(root, "kept.txt", "k\nmine\n");
        run(root, &["switch", "crlf"], daemon);
        let held = std::fs::read_to_string(root.join("kept.txt")).unwrap();
        assert_eq!(held, "k\nmine\n");
        let json = run(root, &["status", "--json"], daemon);
        assert_eq!(listed(&json, "unstaged"), ["kept.txt"]);
        let held = std::fs::read_to_string(root.join("a.txt")).unwrap();
        assert_eq!(held, "a\r\n");
    });
}

#[test]
fn an_undo_writes_them_back_as_the_attribute_file_before_had_them() {
    both_ways(|root, daemon| {
        run(root, &["switch", "crlf"], daemon);
        assert_ends(root, &ALL, "on crlf");
        run(root, &["undo"], daemon);
        assert_ends(root, &[], "undone");
        assert_clean(root, daemon, "undone");
        assert!(run(root, &["status"], daemon).starts_with("On branch main\n"));
    });
}

/// What the snapshot holds is looked at with no scan in between: only a
/// debug build waits for the clock so that a file just written has its
/// stat recorded.
#[test]
#[cfg(debug_assertions)]
fn what_was_recorded_of_a_file_stored_as_before_stands() {
    let dir = branched();
    let root = dir.path();
    run(root, &["status"], false);
    let every = ["a.txt", "kept.txt", "sub/deep.txt", "data.bin"];
    assert!(every.iter().all(|path| recorded(root, path)));
    let outputs = |args: &[&str]| assert!(output(root, args, false).status.success());
    // the attribute file in `sub` says nothing of a file beside `sub`,
    // the one at the root nothing of a file that is no text
    for (to, written) in [("deep", &["sub/deep.txt"][..]), ("crlf", &ALL)] {
        let scan = root.join(".alt/index.scan");
        let before = alt_worktree::Snapshot::load(&scan, alt_git_codec::HashAlgo::Sha1).unwrap();
        outputs(&["switch", to]);
        let after = alt_worktree::Snapshot::load(&scan, alt_git_codec::HashAlgo::Sha1).unwrap();
        for path in every.iter().filter(|path| !written.contains(path)) {
            let stat =
                |s: &alt_worktree::Snapshot| s.entries[s.find(path.as_bytes()).unwrap()].stat;
            assert!(stat(&after).is_some(), "{path} on {to}");
            assert_eq!(stat(&after), stat(&before), "{path} on {to}");
        }
        assert!(every.iter().all(|path| recorded(root, path)), "on {to}");
        outputs(&["switch", "main"]);
        assert!(every.iter().all(|path| recorded(root, path)), "from {to}");
    }
}

/// A file that is as the attribute file to come asks already is not
/// written, and what was recorded of it under the one before is taken
/// back: also where another process holds the lock on the record while
/// the switch ends, which a scan would not wait for.
#[test]
fn what_is_taken_back_of_a_file_is_not_left_in_a_record_another_is_writing() {
    let dir = branched();
    let root = dir.path();
    run(root, &["switch", "crlf"], false);
    write(root, "kept.txt", "k\n");
    assert_clean(root, false, "ending its lines as main has them");
    let stat = || {
        let scan = root.join(".alt/index.scan");
        let held = alt_worktree::Snapshot::load(&scan, alt_git_codec::HashAlgo::Sha1).unwrap();
        held.entries[held.find(b"kept.txt").unwrap()].stat
    };
    assert!(stat().is_some());
    let lock = crate::scan_locked::held_lock(root);
    let mut switch = crate::alt_command();
    switch.current_dir(root).env("ALT_NO_DAEMON", "1");
    let mut switch = switch.args(["switch", "main"]).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));
    drop(lock);
    assert!(switch.wait().unwrap().success());
    assert_eq!(stat(), None);
    assert_clean(root, false, "on main");
}
