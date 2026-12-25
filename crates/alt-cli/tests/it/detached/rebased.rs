//! A rebase of a detached HEAD beside git's: it begins, stops, goes on,
//! is given up and is forgotten as git's does, and HEAD is read alike
//! after each step, on no branch from first to last.

use super::{Both, ended};
use crate::like_git::{SIGNING, alt, git, ok, told};

/// [`Both`] with HEAD detached at `v1`, c2, and k1 made there, which
/// changes `a` where `conflicting`, else a file of its own.
fn detached(conflicting: bool) -> Both {
    let both = Both::new();
    both.both(&["checkout", "v1"]);
    let file = if conflicting { "a" } else { "k" };
    for root in [&both.alt, &both.git] {
        std::fs::write(root.join(file), "k\n").unwrap();
    }
    both.both(&["add", file]);
    both.both(&["commit", "-q", "-m", "k1"]);
    both
}

/// The head of a status: its first paragraph, to the first empty line
/// or the first list of paths, whose hints alt gives only when asked.
fn paragraph(text: &str) -> String {
    let paths = [
        "Unmerged paths:",
        "Changes to be committed:",
        "Changes not staged",
    ];
    let head = |line: &&str| !line.is_empty() && !paths.iter().any(|p| line.starts_with(p));
    let lines = text.lines().take_while(head);
    lines.map(|line| format!("{line}\n")).collect()
}

/// What each read of HEAD gives in `repo`: the first paragraph of the
/// status, the branch list, HEAD's last three log lines, and HEAD's name
/// both ways.
fn reads(repo: &std::path::Path, git_side: bool) -> Vec<(Option<i32>, String, String)> {
    let reads: [&[&str]; 5] = [
        &["status"],
        &["branch"],
        &["reflog", "-n", "3"],
        &["rev-parse", "--abbrev-ref", "HEAD"],
        &["symbolic-ref", "HEAD"],
    ];
    let run = |args: &[&str]| match git_side {
        true => git(repo, args),
        false => alt(repo, args),
    };
    let read = |args: &&[&str]| {
        let (code, out, said) = ended(&run(args));
        let out = if args[0] == "status" {
            paragraph(&out)
        } else {
            out
        };
        (code, out, said)
    };
    reads.iter().map(read).collect()
}

/// The step ends alike in both, each saying `said` on stdout or stderr,
/// or nothing at all where it is empty, and HEAD reads alike after it;
/// what each printed on stdout, alt's first.
fn step(both: &Both, args: &[&str], said: Option<&str>) -> (String, String) {
    let mut ours = crate::alt_command();
    ours.current_dir(&both.alt).env("ALT_NO_DAEMON", "1");
    let mut theirs = alt_testutil::git_command();
    theirs
        .current_dir(&both.git)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("TZ", "UTC");
    let run = |side: &mut alt_os::process::Command| {
        let side = side.envs(SIGNING).env("GIT_EDITOR", "true").args(args);
        side.output().unwrap()
    };
    let (a, g) = (run(&mut ours), run(&mut theirs));
    assert_eq!(a.status.code(), g.status.code(), "{args:?}: {a:?}");
    for (side, o) in [("alt", &a), ("git", &g)] {
        let out = String::from_utf8_lossy(&o.stdout).into_owned();
        let all = out + told(&String::from_utf8_lossy(&o.stderr));
        match said {
            Some("") => assert_eq!(all, "", "{side} {args:?}"),
            Some(said) => assert!(all.contains(said), "{side} {args:?}: {all}"),
            None => {}
        }
    }
    assert_eq!(
        reads(&both.alt, false),
        reads(&both.git, true),
        "after {args:?}"
    );
    let text = |o: &std::process::Output| String::from_utf8_lossy(&o.stdout).into_owned();
    (text(&a), text(&g))
}

const UPDATED: &str = "Successfully rebased and updated detached HEAD.\n";

#[test]
fn a_detached_head_is_rebased_and_stays_detached() {
    let both = detached(false);
    let branches = ok(alt(&both.alt, &["for-each-ref", "refs/heads"]));
    step(&both, &["rebase", "main"], Some(UPDATED));
    assert_eq!(
        ok(alt(&both.alt, &["for-each-ref", "refs/heads"])),
        branches
    );
    assert_eq!(
        ok(alt(&both.alt, &["rev-parse", "HEAD"])),
        ok(git(&both.git, &["rev-parse", "HEAD"]))
    );
}

#[test]
fn a_detached_head_on_top_of_its_base_is_up_to_date() {
    let both = detached(false);
    step(&both, &["rebase", "main"], Some(UPDATED));
    let (ours, theirs) = step(&both, &["rebase", "main"], None);
    assert_eq!(
        (ours.as_str(), theirs.as_str()),
        ("HEAD is up to date.\n", "HEAD is up to date.\n")
    );
}

#[test]
fn a_rebase_of_a_detached_head_stopped_on_a_conflict_goes_on_detached() {
    let both = detached(true);
    step(&both, &["rebase", "main"], None);
    for root in [&both.alt, &both.git] {
        std::fs::write(root.join("a"), "x\n").unwrap();
    }
    both.both(&["add", "a"]);
    step(&both, &["status"], None);
    step(&both, &["rebase", "--continue"], Some(UPDATED));
}

#[test]
fn a_rebase_of_a_detached_head_given_up_goes_back_to_its_commit() {
    let both = detached(true);
    step(&both, &["rebase", "main"], None);
    let printed = step(&both, &["rebase", "--abort"], None);
    assert_eq!(printed, (String::new(), String::new()));
}

#[test]
fn a_rebase_of_a_detached_head_forgotten_leaves_head_where_it_got_to() {
    let both = detached(true);
    step(&both, &["rebase", "main"], None);
    step(&both, &["rebase", "--quit"], Some(""));
}
