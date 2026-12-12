//! A bisect started from a detached HEAD and from a branch, beside git:
//! where HEAD is read to be while it runs, what its reset says, and
//! HEAD's log after each step.

use super::{Both, ended};
use crate::like_git::{alt, git, ok};

/// [`Both`] with c4 and c5 on `main` after c3, which `origin/main` stays at.
fn five() -> Both {
    let both = Both::new();
    for i in 4..=5 {
        for root in [&both.alt, &both.git] {
            std::fs::write(root.join("a"), format!("{i}\n")).unwrap();
        }
        both.both(&["add", "a"]);
        both.both(&["commit", "-q", "-m", &format!("c{i}")]);
    }
    both
}

/// What each read of HEAD gives in `repo`: the whole status, the branch
/// list, HEAD's last two log lines, and HEAD's name both ways.
fn reads(repo: &std::path::Path, git_side: bool) -> Vec<(Option<i32>, String, String)> {
    let reads: [&[&str]; 5] = [
        &["status"],
        &["branch"],
        &["reflog", "-n", "2"],
        &["rev-parse", "--abbrev-ref", "HEAD"],
        &["symbolic-ref", "HEAD"],
    ];
    let run = |args: &[&str]| match git_side {
        true => git(repo, args),
        false => alt(repo, args),
    };
    reads.iter().map(|args| ended(&run(args))).collect()
}

/// The step ends alike in both, and HEAD reads alike after it.
fn step(both: &Both, args: &[&str]) {
    let (a, g) = both.run(args);
    assert_eq!(a.status.code(), g.status.code(), "{args:?}");
    assert_eq!(
        reads(&both.alt, false),
        reads(&both.git, true),
        "after {args:?}"
    );
}

/// The step says the same in both, and HEAD reads alike after it.
fn said_alike(both: &Both, args: &[&str]) {
    let (a, g) = both.run(args);
    assert_eq!(ended(&a), ended(&g), "{args:?}");
    assert_eq!(
        reads(&both.alt, false),
        reads(&both.git, true),
        "after {args:?}"
    );
}

#[test]
fn a_bisect_from_a_detached_head_tests_and_comes_back_to_it() {
    let both = five();
    both.both(&["checkout", "v1"]);
    let branches = ok(alt(&both.alt, &["for-each-ref", "refs/heads"]));
    step(&both, &["bisect", "start", "main", "main~4"]);
    step(&both, &["bisect", "good"]);
    step(&both, &["bisect", "bad"]);
    said_alike(&both, &["bisect", "reset"]);
    assert_eq!(
        ok(alt(&both.alt, &["for-each-ref", "refs/heads"])),
        branches
    );
}

#[test]
fn a_bisect_from_a_detached_head_that_checked_nothing_out_leaves_it_be() {
    let both = five();
    both.both(&["checkout", "v1"]);
    step(&both, &["bisect", "start"]);
    step(&both, &["bisect", "bad"]);
    said_alike(&both, &["bisect", "reset"]);
}

#[test]
fn a_bisect_tested_at_the_commit_it_started_from_logs_no_move() {
    let both = five();
    both.both(&["checkout", "main~2"]);
    step(&both, &["bisect", "start", "main", "main~4"]);
    said_alike(&both, &["bisect", "reset"]);
}

#[test]
fn a_bisect_reset_back_to_a_branch_says_where_head_was() {
    let both = five();
    step(&both, &["bisect", "start", "main", "main~4"]);
    step(&both, &["bisect", "bad"]);
    said_alike(&both, &["bisect", "reset"]);
}

#[test]
fn a_bisect_that_checked_nothing_out_is_already_on_the_branch() {
    let both = five();
    step(&both, &["bisect", "start"]);
    step(&both, &["bisect", "bad"]);
    said_alike(&both, &["bisect", "reset"]);
}

#[test]
fn a_bisect_that_tests_the_commit_of_its_branch_switches_back_without_a_word_of_it() {
    let both = five();
    both.both(&["switch", "-c", "low", "main~2"]);
    step(&both, &["bisect", "start", "main", "main~4"]);
    said_alike(&both, &["bisect", "reset"]);
}
