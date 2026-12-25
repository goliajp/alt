//! A reset and a merge of this build keep the name typed for where HEAD
//! goes in a key of the actor of their ref transaction. The older program
//! passes over a key it does not know: it reads and writes after them as
//! before, and this build still logs them by the name.

use std::fs;
use std::path::Path;

use super::{new_bin, ok, old_bin, run, same_reads};

fn commit(bin: &Path, repo: &Path, name: &str) {
    fs::write(repo.join(name), name).unwrap();
    ok(run(bin, repo, &["add", name]));
    ok(run(bin, repo, &["commit", "-m", name]));
}

/// The last line of HEAD's log as this build tells it, past its id.
fn logged(repo: &Path) -> String {
    let line = ok(run(&new_bin(), repo, &["reflog", "-n", "1"]));
    line.split_once(' ').unwrap().1.to_owned()
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn the_name_a_reset_or_a_merge_keeps_does_not_stop_the_older_program() {
    let tmp = crate::scene::Scene::new();
    let repo = tmp.path();
    let (old, new) = (old_bin(), new_bin());
    ok(run(&new, repo, &["init"]));
    commit(&new, repo, "c1");
    commit(&new, repo, "c2");
    ok(run(&new, repo, &["tag", "v1"]));
    ok(run(&new, repo, &["switch", "-c", "side"]));
    commit(&new, repo, "s1");
    ok(run(&new, repo, &["switch", "main"]));

    ok(run(&new, repo, &["reset", "--hard", "HEAD~1"]));
    assert_eq!(logged(repo), "HEAD@{0}: reset: moving to HEAD~1\n");
    same_reads(&old, repo);
    commit(&old, repo, "by-old");
    ok(run(&new, repo, &["reset", "--hard", "HEAD~1"]));
    ok(run(&new, repo, &["merge", "v1"]));
    assert_eq!(logged(repo), "HEAD@{0}: merge v1: Fast-forward\n");
    same_reads(&old, repo);
    commit(&old, repo, "by-old-again");
    ok(run(
        &new,
        repo,
        &["merge", "--no-ff", "-m", "joined", "side"],
    ));
    let made = "HEAD@{0}: merge side: Merge made by the 'ort' strategy.\n";
    assert_eq!(logged(repo), made);
    same_reads(&old, repo);
    commit(&old, repo, "after-the-merge");
    ok(run(&old, repo, &["undo"]));
    same_reads(&old, repo);
    ok(run(&new, repo, &["verify"]));
}
