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

#[test]
fn a_bisect_marks_the_checkout_after_leaving_its_scratch_ref() {
    for (verdict, args) in [
        ("good", &["checkout", "-q", "-f", "test-here"][..]),
        ("bad", &["checkout", "-q", "--detach", "test-here"][..]),
    ] {
        let both = five();
        both.both(&["branch", "test-here", "main~3"]);
        both.both(&["bisect", "start", "main", "main~4"]);
        both.both(args);
        let (a, g) = both.run(&["bisect", verdict]);
        assert_eq!(ended(&a), ended(&g), "{verdict}");
        for read in [&["rev-parse", "HEAD"][..], &["status", "--short"][..]] {
            assert_eq!(
                ended(&alt(&both.alt, read)),
                ended(&git(&both.git, read)),
                "{read:?}"
            );
        }
        let (a, g) = both.run(&["bisect", "reset"]);
        assert_eq!(a.status.code(), g.status.code());
        assert_eq!(
            ok(alt(&both.alt, &["rev-parse", "--abbrev-ref", "HEAD"])),
            "main
"
        );
        assert_eq!(
            std::fs::read(both.alt.join("a")).unwrap(),
            std::fs::read(both.git.join("a")).unwrap()
        );
    }
}

#[test]
fn a_bisect_reset_after_another_checkout_is_refused_before_writing() {
    let both = five();
    both.both(&["bisect", "start", "main", "main~4"]);
    both.both(&["checkout", "-q", "--detach", "main~3"]);
    let scene = crate::scene::Scene::new();
    let work = scene.path().join("elsewhere");
    let held = alt(
        &both.alt,
        &[
            "workspace",
            "add",
            "elsewhere",
            work.to_str().unwrap(),
            "main",
        ],
    );
    assert!(
        !held.status.success(),
        "the starting branch is still in use"
    );
    let state_path = both.alt.join(".alt/BISECT_STATE");
    let state = std::fs::read(&state_path).unwrap();
    let index = ok(alt(&both.alt, &["ls-files", "--stage"]));
    let head = ok(alt(&both.alt, &["rev-parse", "HEAD"]));
    std::fs::write(
        both.alt.join("a"),
        b"local
",
    )
    .unwrap();
    assert!(!alt(&both.alt, &["bisect", "reset"]).status.success());
    assert_eq!(std::fs::read(&state_path).unwrap(), state);
    assert_eq!(ok(alt(&both.alt, &["ls-files", "--stage"])), index);
    assert_eq!(ok(alt(&both.alt, &["rev-parse", "HEAD"])), head);
    assert_eq!(
        std::fs::read(both.alt.join("a")).unwrap(),
        b"local
"
    );
    ok(alt(&both.alt, &["checkout", "--", "a"]));
    ok(alt(&both.alt, &["bisect", "reset"]));
    assert!(!state_path.exists());
    ok(alt(&both.alt, &["undo"]));
    assert_eq!(std::fs::read(&state_path).unwrap(), state);
    assert_eq!(ok(alt(&both.alt, &["rev-parse", "HEAD"])), head);
}
