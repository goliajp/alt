//! `alt bisect`: finds the commit that introduced a change, stepping by hand
//! or with `run`, and agrees with git on the answer.

use std::path::Path;
use std::process::Output;

#[cfg(debug_assertions)]
mod recovery;

fn alt(repo: &Path, args: &[&str]) -> Output {
    crate::alt_command()
        .current_dir(repo)
        .env("ALT_NO_DAEMON", "1")
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn bisect_run_waits_for_both_verdicts_before_running_the_command() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    with_a_file_that_leaves(root);
    for start in [&["bisect", "start"][..], &["bisect", "start", "main"]] {
        ok(alt(root, start));
        let path = root.join(".alt/BISECT_STATE");
        let before = std::fs::read(&path).unwrap();
        let failed = alt(root, &["bisect", "run", "touch ran"]);
        let said = String::from_utf8_lossy(&failed.stderr);
        assert_eq!(failed.status.code(), Some(1), "{said}");
        assert!(said.contains("mark both a good and a bad commit"), "{said}");
        assert!(!root.join("ran").exists());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        ok(alt(root, &["bisect", "reset"]));
    }
}

fn git(repo: &Path, args: &[&str]) -> Output {
    alt_testutil::git_command()
        .arg("-C")
        .arg(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .env("GIT_COMMITTER_NAME", "tester")
        .env("GIT_COMMITTER_EMAIL", "t@e")
        .args(args)
        .output()
        .unwrap()
}

fn ok(o: Output) -> String {
    assert!(
        o.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// Twelve commits; the seventh adds `bug.txt`, which stays from then on.
fn history(root: &Path, run: &dyn Fn(&[&str]) -> Output) {
    for i in 1..=12 {
        std::fs::write(root.join("n.txt"), format!("{i}\n")).unwrap();
        if i == 7 {
            std::fs::write(root.join("bug.txt"), "bug\n").unwrap();
        }
        ok(run(&["add", "."]));
        ok(run(&["commit", "-m", &format!("c{i}")]));
    }
}

/// The subject named in "<oid> is the first 'bad' commit" output.
fn first_bad(out: &str, subject_of: &dyn Fn(&str) -> String) -> String {
    let oid = out
        .lines()
        .find_map(|l| l.strip_suffix(" is the first 'bad' commit"))
        .unwrap_or_else(|| panic!("no verdict in:\n{out}"));
    subject_of(oid)
}

fn subject(cat: &str) -> String {
    cat.split_once("\n\n")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap()
        .to_owned()
}

#[test]
fn bisect_run_finds_the_same_commit_as_git() {
    let (a, g) = (
        alt_os::temp::tempdir().unwrap(),
        alt_os::temp::tempdir().unwrap(),
    );
    let (a, g) = (a.path(), g.path());
    ok(alt(a, &["init", "."]));
    ok(git(g, &["init", "-q", "-b", "main"]));
    history(a, &|args| alt(a, args));
    history(g, &|args| git(g, args));

    let judge = ["sh", "-c", "test ! -f bug.txt"];
    ok(alt(a, &["bisect", "start", "main", "main~11"]));
    let alt_out = ok(alt(a, &[&["bisect", "run"][..], &judge].concat()));
    ok(git(g, &["bisect", "start", "main", "main~11"]));
    let git_out = ok(git(g, &[&["bisect", "run"][..], &judge].concat()));

    let alt_bad = first_bad(&alt_out, &|o| subject(&ok(alt(a, &["cat-file", "-p", o]))));
    let git_bad = first_bad(&git_out, &|o| subject(&ok(git(g, &["cat-file", "-p", o]))));
    assert_eq!(alt_bad, git_bad);
    assert_eq!(alt_bad, "c7");
    ok(alt(a, &["bisect", "reset"]));
}

#[test]
fn stepping_by_hand_narrows_to_the_first_bad_commit() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    ok(alt(root, &["init", "."]));
    history(root, &|args| alt(root, args));
    let mut out = ok(alt(root, &["bisect", "start"]));
    assert!(
        out.contains("waiting for both 'good' and 'bad' commits"),
        "{out}"
    );
    out = ok(alt(root, &["bisect", "bad"]));
    assert!(
        out.contains("waiting for 'good' commit(s), 'bad' commit known"),
        "{out}"
    );
    out = ok(alt(root, &["bisect", "good", "main~11"]));
    let mut steps = 0;
    while !out.contains("is the first 'bad' commit") {
        assert!(out.contains("Bisecting: "), "{out}");
        let verdict = if root.join("bug.txt").exists() {
            "bad"
        } else {
            "good"
        };
        out = ok(alt(root, &["bisect", verdict]));
        steps += 1;
        assert!(steps < 6, "12 commits need at most 4 steps");
    }
    let bad = first_bad(&out, &|o| subject(&ok(alt(root, &["cat-file", "-p", o]))));
    assert_eq!(bad, "c7");
}

#[test]
fn reset_returns_to_the_branch_and_other_commands_wait_meanwhile() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    ok(alt(root, &["init", "."]));
    history(root, &|args| alt(root, args));
    let tip = ok(alt(root, &["rev-parse", "main"]));
    ok(alt(root, &["bisect", "start", "main", "main~11"]));
    assert_ne!(std::fs::read_to_string(root.join("n.txt")).unwrap(), "12\n");

    assert!(!alt(root, &["switch", "-c", "x"]).status.success());
    let c = alt(root, &["commit", "--allow-empty", "-m", "mid-bisect"]);
    assert!(String::from_utf8_lossy(&c.stderr).contains("a bisect is in progress"));

    ok(alt(root, &["bisect", "reset"]));
    assert_eq!(ok(alt(root, &["rev-parse", "main"])), tip);
    assert_eq!(std::fs::read_to_string(root.join("n.txt")).unwrap(), "12\n");
    let st = ok(alt(root, &["status"]));
    assert!(
        st.contains("On branch main") && st.contains("working tree clean"),
        "{st}"
    );
}

#[test]
fn skipped_commits_are_stepped_around() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    ok(alt(root, &["init", "."]));
    history(root, &|args| alt(root, args));
    // c3 cannot be tested; the search goes around it and still ends on c7
    // (skipping c6 instead would leave c6 or c7 undecided, as in git)
    ok(alt(root, &["bisect", "start", "main", "main~11"]));
    ok(alt(root, &["bisect", "skip", "main~9"]));
    let out = ok(alt(
        root,
        &["bisect", "run", "sh", "-c", "test ! -f bug.txt"],
    ));
    let bad = first_bad(&out, &|o| subject(&ok(alt(root, &["cat-file", "-p", o]))));
    assert_eq!(bad, "c7");
    ok(alt(root, &["bisect", "reset"]));
    assert_eq!(
        ok(alt(root, &["rev-parse", "HEAD"])),
        ok(alt(root, &["rev-parse", "main"]))
    );
}

/// Eight commits; `early` is there from the first to the sixth.
fn with_a_file_that_leaves(root: &Path) {
    ok(alt(root, &["init", "."]));
    for i in 1..=8 {
        std::fs::write(root.join("n.txt"), format!("{i}\n")).unwrap();
        match i {
            1 => std::fs::write(root.join("early"), "early\n").unwrap(),
            7 => std::fs::remove_file(root.join("early")).unwrap(),
            _ => {}
        }
        ok(alt(root, &["add", "-A"]));
        ok(alt(root, &["commit", "-m", &format!("c{i}")]));
    }
}

fn refused(out: &Output) -> String {
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(1), "{said}");
    let why = "untracked working tree file 'early' would be overwritten";
    assert!(said.contains(why), "{said}");
    said
}

/// The checkout of the first commit to test is refused before anything
/// of a bisection is there: HEAD is on the branch, and nothing is kept.
#[test]
fn a_bisection_does_not_begin_where_its_first_checkout_is_refused() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    with_a_file_that_leaves(root);
    std::fs::write(root.join("early"), "mine\n").unwrap();
    let at = crate::like_git::heads(root);
    refused(&alt(root, &["bisect", "start", "main", "main~7"]));
    assert!(!root.join(".alt/BISECT_STATE").exists());
    assert_eq!(crate::like_git::heads(root), at);
    assert!(ok(alt(root, &["status"])).contains("On branch main"));
    let none = alt(root, &["bisect", "reset"]);
    let said = String::from_utf8_lossy(&none.stderr).into_owned();
    assert!(said.contains("no bisect in progress"), "{said}");
    assert_eq!(
        std::fs::read_to_string(root.join("early")).unwrap(),
        "mine\n"
    );
    // out of its way, it begins
    std::fs::remove_file(root.join("early")).unwrap();
    let began = ok(alt(root, &["bisect", "start", "main", "main~7"]));
    assert!(began.contains("Bisecting: "), "{began}");
}

/// A verdict whose next checkout is refused is not kept: the bisection
/// is where it was, and says so.
#[test]
fn a_verdict_is_not_kept_where_the_checkout_it_leads_to_is_refused() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    with_a_file_that_leaves(root);
    ok(alt(root, &["bisect", "start"]));
    ok(alt(root, &["bisect", "bad"]));
    let kept = || std::fs::read_to_string(root.join(".alt/BISECT_STATE")).unwrap();
    let at = || ok(alt(root, &["rev-parse", "HEAD"]));
    let before = (kept(), at());
    std::fs::write(root.join("early"), "mine\n").unwrap();
    let said = refused(&alt(root, &["bisect", "good", "main~7"]));
    let still = "hint: the bisection is still in progress, and this verdict of it is not kept";
    assert!(said.contains(still), "{said}");
    assert_eq!((kept(), at()), before);
    assert_eq!(std::fs::read_to_string(root.join("n.txt")).unwrap(), "8\n");
    std::fs::remove_file(root.join("early")).unwrap();
    let went = ok(alt(root, &["bisect", "good", "main~7"]));
    assert!(went.contains("Bisecting: "), "{went}");
}

/// A command that writes holds the workspace from before it looks at
/// anything: no other command of the workspace comes between what it
/// finds and what it does. A bisection is such a command, and so is the
/// switch to a branch.
#[test]
fn a_command_that_writes_holds_the_workspace_from_where_it_begins() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    with_a_file_that_leaves(root);
    let hold = root.join(".alt/begun");
    let asked: [&[&str]; 2] = [
        &["switch", "-c", "other"],
        &["bisect", "start", "main", "main~7"],
    ];
    for args in asked {
        let mut begun = crate::alt_command();
        begun.current_dir(root).env("ALT_NO_DAEMON", "1");
        begun.env("ALT_HOLD_AT", format!("write-begun:{}", hold.display()));
        begun.args(args).stdout(alt_os::process::Stdio::piped());
        let mut begun = begun.spawn().unwrap();
        while !hold.exists() {
            let ended = begun.try_wait().unwrap();
            assert!(ended.is_none(), "{args:?} ended before it began: {ended:?}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // nothing of a bisection is there yet
        assert!(!root.join(".alt/BISECT_STATE").exists());
        let mut lock = std::fs::File::options();
        let lock = lock.read(true).write(true);
        let lock = lock.open(root.join(".alt/write.lock")).unwrap();
        let free = alt_os::lock::try_acquire(&lock, alt_os::lock::Mode::Exclusive).unwrap();
        assert!(!free, "the workspace is not held as {args:?} begins");
        drop(lock);
        std::fs::remove_file(&hold).unwrap();
        ok(begun.wait_with_output().unwrap());
    }
    assert!(root.join(".alt/BISECT_STATE").exists());
}
