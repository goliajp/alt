//! A rebase this build stopped on a conflict, of a branch and of a
//! detached HEAD, before an older build: the state now lists the steps
//! done, and names a detached HEAD, in lines the older build does not
//! know; it refuses to read the state, writes nothing of it, and this
//! build goes on with the rebase.

use std::fs;
use std::path::Path;

use super::detached::{changed, read_by_new, stored};
use super::{new_bin, ok, old_bin, run};

/// How HEAD stands as the rebase begins.
#[derive(Clone, Copy)]
enum Head {
    /// on `side`
    OnBranch,
    /// detached at the commit of `side` by a checkout of this build,
    /// which keeps the name it was given in a record the older build
    /// does not know
    CheckedOut,
    /// detached at the commit of `side` by an import, which keeps none
    Imported,
}

/// `side` off c1 with s1, which changes `a` as c2 on `main` does, made
/// in `repo` by `bin`.
fn sides(bin: &Path, repo: &Path) {
    let commit = |content: &str, message: &str| {
        fs::write(repo.join("a"), content).unwrap();
        ok(run(bin, repo, &["add", "a"]));
        ok(run(bin, repo, &["commit", "-m", message]));
    };
    commit("1\n", "c1");
    ok(run(bin, repo, &["branch", "side"]));
    commit("2\n", "c2");
    ok(run(bin, repo, &["switch", "side"]));
    commit("s\n", "s1");
}

/// The rebase onto `main` of [`sides`], stopped on s1 by this build,
/// with HEAD as `head` as it began; the repository it is in.
fn stopped(root: &Path, head: Head) -> std::path::PathBuf {
    let new = new_bin();
    let repo = root.join("repo");
    match head {
        Head::Imported => {
            let up = root.join("up");
            fs::create_dir_all(&up).unwrap();
            let git = |args: &[&str]| crate::like_git::ok(crate::like_git::git(&up, args));
            git(&["init", "-q", "."]);
            let commit = |content: &str, message: &str| {
                fs::write(up.join("a"), content).unwrap();
                git(&["add", "a"]);
                git(&["commit", "-q", "-m", message]);
            };
            commit("1\n", "c1");
            git(&["branch", "side"]);
            commit("2\n", "c2");
            git(&["checkout", "-q", "side"]);
            commit("s\n", "s1");
            git(&["checkout", "-q", "--detach"]);
            ok(run(&new, &up, &["import", repo.to_str().unwrap()]));
        }
        Head::OnBranch | Head::CheckedOut => {
            fs::create_dir_all(&repo).unwrap();
            ok(run(&new, &repo, &["init"]));
            sides(&new, &repo);
        }
    }
    if let Head::CheckedOut = head {
        let at = ok(run(&new, &repo, &["rev-parse", "HEAD"]));
        ok(run(&new, &repo, &["checkout", "-q", at.trim()]));
    }
    let o = run(&new, &repo, &["rebase", "main"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    repo
}

/// How the older build ends a command: its code, the first line it
/// prints, what it says but for the line naming its request, and the
/// files it leaves that were not there before, its records of requests
/// left out.
type Ended = (Option<i32>, String, String, Vec<String>);

/// What the older build ends each read and each step of the rebase it
/// knows with.
fn by_old(repo: &Path) -> Vec<Ended> {
    let mut found = Vec::new();
    for args in [
        &["status"][..],
        &["branch"],
        &["rebase", "--continue"],
        &["rebase", "--abort"],
    ] {
        let before = stored(repo);
        let o = run(&old_bin(), repo, args);
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let first = text(&o.stdout)
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        let said = text(&o.stderr);
        let said = said.lines().filter(|l| !l.starts_with("request: "));
        let said = said.map(|l| format!("{l}\n")).collect();
        let left = changed(&before, &stored(repo));
        let kept = |name: &String| {
            !name.starts_with(".alt/requests/") && !name.starts_with(".alt/submissions/")
        };
        found.push((
            o.status.code(),
            first,
            said,
            left.into_iter().filter(kept).collect(),
        ));
    }
    found
}

/// The older build reads and refuses as `expected`, and leaves the
/// repository as this build reads it; this build then ends the rebase.
fn refused(head: Head, expected: &[Ended]) {
    let tmp = crate::scene::Scene::new();
    let repo = stopped(tmp.path(), head);
    let read = read_by_new(&repo);
    let found = by_old(&repo);
    assert_eq!(found, expected, "{found:#?}");
    assert_eq!(read_by_new(&repo), read);
    ok(run(&new_bin(), &repo, &["rebase", "--abort"]));
    ok(run(&new_bin(), &repo, &["verify"]));
}

/// What the older build ends its reads and the steps it knows with, as
/// it refuses with `refusal`: the reads do not open the state and say
/// HEAD is on the scratch ref of the rebase, which they knew no better
/// before; the steps write nothing but the records of their requests.
fn expected(refusal: &str) -> Vec<Ended> {
    let read = |first: &str, left: &[&str]| {
        let left = left.iter().map(|name| name.to_string()).collect();
        (Some(0), first.to_owned(), String::new(), left)
    };
    let refused = (
        Some(75),
        String::new(),
        format!("fatal: {refusal}\n"),
        Vec::new(),
    );
    vec![
        read("On branch rebase/default", &[".alt/index.scan"]),
        read("  main", &[]),
        refused.clone(),
        refused,
    ]
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn an_older_build_refuses_a_rebase_of_a_branch_this_build_stopped() {
    refused(Head::OnBranch, &expected("corrupt REBASE_STATE"));
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn an_older_build_refuses_a_rebase_of_a_head_this_build_detached() {
    let unknown = "unknown field `head_to`, expected one of `version`, `effects`, \
                   `workspace`, `inverse_of`, `checkout`, `request_id` at line 1 column 574";
    refused(Head::CheckedOut, &expected(unknown));
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn an_older_build_refuses_a_rebase_of_a_head_an_import_detached() {
    refused(Head::Imported, &expected("corrupt REBASE_STATE"));
}
