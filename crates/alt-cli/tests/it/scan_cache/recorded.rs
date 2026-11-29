//! What a checkout leaves in the snapshot of the files it wrote.

use std::path::Path;

use super::{alt, ok, repo, status, write};

/// The stat the snapshot holds for `path`, when it is the one the file
/// shows now.
pub(crate) fn recorded(root: &Path, path: &str) -> bool {
    let scan = root.join(".alt/index.scan");
    let snapshot = alt_worktree::Snapshot::load(&scan, alt_git_codec::HashAlgo::Sha1).unwrap();
    let at = snapshot.find(path.as_bytes()).unwrap();
    let now = alt_worktree::FileStat::of(&std::fs::symlink_metadata(root.join(path)).unwrap());
    snapshot.entries[at].stat == Some(now)
}

/// A file is recorded by the stat it has right after the switch wrote
/// it where it took its name in a later tick of the clock than it was
/// written in, and the switch ended in a later one still: here the
/// switch waits for each, which a debug build can be told to. One that
/// is written and named within a tick is left for the next scan.
#[test]
#[cfg(debug_assertions)]
fn a_switch_records_the_stat_of_the_files_it_writes() {
    let dir = repo();
    let root = dir.path();
    let files: Vec<String> = (0..40).map(|f| format!("many/f{f}.txt")).collect();
    for file in &files {
        write(root, file, "main\n");
    }
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "many"]));
    ok(alt(root, &["switch", "-c", "other"]));
    for file in &files {
        write(root, file, "other\n");
    }
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "other"]));
    for to in ["main", "other"] {
        let mut switch = crate::alt_command();
        switch
            .current_dir(root)
            .env("ALT_NO_DAEMON", "1")
            .env("ALT_TICKS", "named,end")
            .args(["switch", to]);
        ok(switch.output().unwrap());
        let recorded = files.iter().filter(|file| recorded(root, file)).count();
        assert_eq!(recorded, files.len(), "switch to {to}");
        // the status that follows has nothing to learn
        let scan = std::fs::read(root.join(".alt/index.scan")).unwrap();
        assert_eq!(
            status(root),
            format!("On branch {to}\nnothing to commit, working tree clean\n")
        );
        assert_eq!(std::fs::read(root.join(".alt/index.scan")).unwrap(), scan);
    }
}
