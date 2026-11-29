//! A snapshot file of the version before this build's may hold a record
//! that hides a change: a build that recorded the stat of a file beside
//! an entry the file was not written from left such files. This build
//! believes nothing of them, in whichever workspace; the older build
//! makes its own again, and both list what is there.

use std::path::Path;

use alt_git_codec::HashAlgo;
use alt_git_index::Index;
use alt_worktree::{FileStat, Snapshot};

use crate::scan_daemon::{Stop, daemon_pid, run, write};
use crate::written_unstaged::listed;

const ALGO: HashAlgo = HashAlgo::Sha1;

/// Puts beside the index in `control` a snapshot of it, of the layout
/// `version`, that says of the file at `path` in the tree `root`, as it
/// is now, that it holds what the index names there.
pub(crate) fn deny_change(root: &Path, control: &Path, path: &str, version: u32) {
    let index = std::fs::read(control.join("index")).unwrap();
    let id = &index[index.len() - ALGO.raw_len()..];
    let parsed = Index::parse(&index, ALGO).unwrap();
    let mut snapshot = Snapshot::of_index(&parsed, id, ALGO, None);
    let at = snapshot.find(path.as_bytes()).unwrap();
    let meta = std::fs::symlink_metadata(root.join(path)).unwrap();
    snapshot.set_stat(at, Some(FileStat::of(&meta)));
    let mut bytes = snapshot.encode();
    let body = bytes.len() - 32;
    bytes[8..12].copy_from_slice(&version.to_le_bytes());
    let sum = alt_hash::blake3::hash(&bytes[..body]);
    bytes[body..].copy_from_slice(sum.as_bytes());
    // as another file, which a process that holds a copy of the one
    // before tells from it whatever the clock says
    let beside = control.join("index.scan.put");
    std::fs::write(&beside, bytes).unwrap();
    std::fs::rename(beside, control.join("index.scan")).unwrap();
}

/// A repository with `a.txt` and `sub/b.txt` committed.
pub(crate) fn committed(root: &Path) {
    run(root, &["init"], false);
    write(root, "a.txt", "committed\n");
    write(root, "sub/b.txt", "b\n");
    run(root, &["add", "-A"], false);
    run(root, &["commit", "-m", "base"], false);
}

const STATUS: [&str; 2] = ["status", "--json"];

fn unstaged(root: &Path, daemon: bool) -> Vec<String> {
    listed(&run(root, &STATUS, daemon), "unstaged")
}

#[test]
fn a_record_of_this_version_hides_and_one_of_the_version_before_does_not() {
    for daemon in [false, true] {
        let dir = alt_os::temp::tempdir().unwrap();
        let root = dir.path();
        committed(root);
        write(root, "a.txt", "changed since\n");
        // what the record does where it is believed
        deny_change(root, &root.join(".alt"), "a.txt", 2);
        assert!(run(root, &STATUS, false).contains("\"clean\":true"));
        deny_change(root, &root.join(".alt"), "a.txt", 1);
        assert_eq!(unstaged(root, daemon), ["a.txt"], "daemon {daemon}");
        let _stop = daemon.then(|| Stop(daemon_pid(root), false));
        assert_eq!(unstaged(root, !daemon), ["a.txt"], "daemon {daemon}");
        // the commands that go by the same scan take the file with them
        run(root, &["add", "-A"], daemon);
        let said = run(root, &STATUS, daemon);
        assert_eq!(listed(&said, "staged"), ["a.txt"], "daemon {daemon}");
    }
}

#[test]
fn a_record_of_the_version_before_hides_nothing_in_a_workspace_beside() {
    for daemon in [false, true] {
        let dir = alt_os::temp::tempdir().unwrap();
        let root = dir.path().join("main");
        std::fs::create_dir(&root).unwrap();
        committed(&root);
        let tree = dir.path().join("beside");
        let added = ["workspace", "add", "ws", tree.to_str().unwrap()];
        run(&root, &added, false);
        write(&tree, "sub/b.txt", "changed since\n");
        let control = root.join(".alt/workspaces/ws");
        deny_change(&tree, &control, "sub/b.txt", 2);
        assert!(run(&tree, &STATUS, false).contains("\"clean\":true"));
        deny_change(&tree, &control, "sub/b.txt", 1);
        assert_eq!(unstaged(&tree, daemon), ["sub/b.txt"], "daemon {daemon}");
        let _stop = daemon.then(|| Stop(daemon_pid(&root), false));
        // the first workspace has its own snapshot, and nothing changed there
        assert!(run(&root, &STATUS, daemon).contains("\"clean\":true"));
    }
}
