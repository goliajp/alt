//! What the caller's override lets past the protection of a flow branch
//! is marked in the op log by this build. The older program reads the
//! log before every write: the mark is nothing that stops it.

use std::fs;
use std::path::Path;

use super::{new_bin, ok, old_bin, same_reads};

/// `args` by `bin`, let past the protection of the branch.
fn overriding(bin: &Path, repo: &Path, args: &[&str]) -> String {
    let run = crate::alt_at(bin)
        .current_dir(repo)
        .env("ALT_NO_DAEMON", "1")
        .env("ALT_PROTECTED_OVERRIDE", "1")
        .args(args)
        .output()
        .unwrap();
    ok(run)
}

fn commit(bin: &Path, repo: &Path, name: &str) {
    fs::write(repo.join(name), name).unwrap();
    overriding(bin, repo, &["add", name]);
    overriding(bin, repo, &["commit", "-m", name]);
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn what_the_override_let_through_does_not_stop_the_older_program() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let repo = tmp.path();
    let (old, new) = (old_bin(), new_bin());
    overriding(&new, repo, &["init"]);
    commit(&new, repo, "base");
    overriding(&new, repo, &["flow", "init"]);
    overriding(&new, repo, &["switch", "develop"]);

    // a commit on develop, which only the override lets through
    commit(&new, repo, "by-new");
    let marked = |bin: &Path| {
        let log = overriding(bin, repo, &["op-log", "--json"]);
        log.matches(r#""protected_override":true"#).count()
    };
    assert_eq!(marked(&new), 1);
    // the older program reads, writes and lists the log as before
    overriding(&old, repo, &["status"]);
    overriding(&old, repo, &["op-log", "--json"]);
    commit(&old, repo, "by-old");
    same_reads(&old, repo);
    // and this one after it; what the older one let through has no mark
    commit(&new, repo, "by-new-again");
    assert_eq!(marked(&new), 2);
    overriding(&old, repo, &["switch", "-c", "feature/x"]);
    commit(&old, repo, "on-a-branch");
    overriding(&new, repo, &["switch", "develop"]);
    overriding(
        &new,
        repo,
        &["merge", "--no-ff", "-m", "merged", "feature/x"],
    );
    assert_eq!(marked(&new), 3);
    overriding(&old, repo, &["undo"]);
    same_reads(&old, repo);
}
