//! A rebase this build stopped on a conflict, of a branch and of a
//! detached HEAD, before an older build: the state now lists the steps
//! done, and names a detached HEAD, in lines the older build does not
//! know; it refuses to read the state, writes nothing of it, and this
//! build goes on with the rebase.

use std::fs;

use super::detached::{changed, ended, read_by_new, stored};
use super::{new_bin, ok, old_bin, run};

/// `side` off c1 with s1, which changes `a` as c2 on `main` does, and
/// the rebase of `side`, or of its commit detached where `detached`,
/// onto `main` stopped on s1 by this build.
fn stopped(repo: &std::path::Path, detached: bool) {
    let new = new_bin();
    ok(run(&new, repo, &["init"]));
    let commit = |content: &str, message: &str| {
        fs::write(repo.join("a"), content).unwrap();
        ok(run(&new, repo, &["add", "a"]));
        ok(run(&new, repo, &["commit", "-m", message]));
    };
    commit("1\n", "c1");
    ok(run(&new, repo, &["branch", "side"]));
    commit("2\n", "c2");
    ok(run(&new, repo, &["switch", "side"]));
    commit("s\n", "s1");
    if detached {
        let at = ok(run(&new, repo, &["rev-parse", "HEAD"]));
        ok(run(&new, repo, &["checkout", "-q", at.trim()]));
    }
    let o = run(&new, repo, &["rebase", "main"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
}

/// What the older build ends each read and each step of the rebase
/// with, and the files it leaves that were not there before.
fn by_old(repo: &std::path::Path) -> Vec<(Option<i32>, String, Vec<String>)> {
    let mut found = Vec::new();
    for args in [
        &["status"][..],
        &["rebase", "--continue"],
        &["rebase", "--abort"],
        &["rebase", "--quit"],
    ] {
        let before = stored(repo);
        let (code, said, _) = ended(&old_bin(), repo, args);
        found.push((code, said, changed(&before, &stored(repo))));
    }
    found
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn an_older_build_refuses_a_rebase_of_a_branch_this_build_stopped() {
    let tmp = crate::scene::Scene::new();
    let repo = tmp.path();
    stopped(repo, false);
    let read = read_by_new(repo);
    let found = by_old(repo);
    assert_eq!(found, Vec::new(), "{found:#?}");
    assert_eq!(read_by_new(repo), read);
    fs::write(repo.join("a"), "x\n").unwrap();
    ok(run(&new_bin(), repo, &["add", "a"]));
    ok(run(&new_bin(), repo, &["rebase", "--continue"]));
    ok(run(&new_bin(), repo, &["verify"]));
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn an_older_build_refuses_a_rebase_of_a_detached_head_this_build_stopped() {
    let tmp = crate::scene::Scene::new();
    let repo = tmp.path();
    stopped(repo, true);
    let read = read_by_new(repo);
    let found = by_old(repo);
    assert_eq!(found, Vec::new(), "{found:#?}");
    assert_eq!(read_by_new(repo), read);
    ok(run(&new_bin(), repo, &["rebase", "--abort"]));
    let status = ok(run(&new_bin(), repo, &["status"]));
    assert!(status.starts_with("HEAD detached at "), "{status}");
    ok(run(&new_bin(), repo, &["verify"]));
}
