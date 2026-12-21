//! `checkout -f` and `switch -f` / `--discard-changes` beside git's: what
//! is not committed is thrown away, to a branch or to a detached HEAD,
//! and what a merge, a cherry-pick, a revert or a rebase stopped on; and
//! a checkout without it while a merge is under way.

use super::last_logged;
use crate::like_git::{Pair, alt, ok};

/// `main` with c1 (a and b) and c2 (a again), `v1` at c1, and `side` off
/// c1 with s1, which changes a and adds c and u; HEAD on `main`.
fn apart() -> Pair {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.write("b", "1\n");
    pair.commit_all("c1");
    pair.both(&["tag", "v1"]);
    pair.both(&["branch", "side"]);
    pair.write("a", "2\n");
    pair.commit_all_at("c2", 1_700_000_010);
    pair.both(&["switch", "-q", "side"]);
    for path in ["a", "c", "u"] {
        pair.write(path, "s\n");
    }
    pair.commit_all_at("s1", 1_700_000_020);
    pair.both(&["switch", "-q", "main"]);
    // as the git beside it has it
    ok(alt(&pair.alt, &["config", "advice.detachedHead", "false"]));
    pair
}

/// A change to a that is staged, one to b that is not, and u, which
/// nothing tracks and side has.
fn dirty(pair: &Pair) {
    pair.write("a", "staged\n");
    pair.both(&["add", "a"]);
    pair.write("b", "unstaged\n");
    pair.write("u", "untracked\n");
}

/// Whether alt and git each keep the message of a merge.
fn messages(pair: &Pair) -> [bool; 2] {
    let alt = pair.alt.join(".alt/MERGE_MSG").exists();
    [alt, pair.git.join(".git/MERGE_MSG").exists()]
}

/// The index, the files, the branches, the short status and the last
/// line of HEAD's log are the same in both.
fn same_after(pair: &Pair, args: &[&str]) {
    pair.assert_same_state();
    pair.same(&["status", "--short"]);
    assert_eq!(last_logged(&pair.alt), last_logged(&pair.git), "{args:?}");
}

#[test]
fn local_changes_are_thrown_away_to_a_branch_or_a_commit() {
    let moves: [&[&str]; 14] = [
        &["checkout", "-f", "v1"],
        &["checkout", "--force", "side"],
        &["checkout", "-q", "-f", "side"],
        &["checkout", "--progress", "--force", "side"],
        &["checkout", "--no-progress", "-f", "--detach", "side"],
        &["switch", "-f", "side"],
        &["switch", "--force", "--progress", "side"],
        &["switch", "-f", "--detach", "v1"],
        &["switch", "--force", "--detach", "v1"],
        &["checkout", "-f", "-b", "nb", "side"],
        &["switch", "-f", "-c", "nb", "side"],
        &["switch", "-f", "-C", "nb", "v1"],
        &["switch", "-f", "-c", "nb"],
        &["checkout", "-f", "-b", "nb"],
    ];
    for args in moves {
        let pair = apart();
        dirty(&pair);
        pair.exact(args, 0);
        same_after(&pair, args);
    }
}

#[test]
fn local_changes_are_thrown_away_where_head_stays() {
    // git logs a checkout to the branch HEAD is on, which alt does not
    let stays: [&[&str]; 5] = [
        &["checkout", "-f"],
        &["checkout", "-f", "HEAD"],
        &["checkout", "-f", "@"],
        &["checkout", "-f", "main"],
        &["switch", "--discard-changes", "main"],
    ];
    for args in stays {
        let pair = apart();
        dirty(&pair);
        pair.exact(args, 0);
        pair.assert_same_state();
        pair.same(&["status", "--short"]);
    }
    // detached at the commit already
    let pair = apart();
    pair.both(&["checkout", "-q", "--detach", "v1"]);
    pair.write("b", "unstaged\n");
    pair.exact(&["checkout", "-f", "--detach", "v1"], 0);
    same_after(&pair, &["checkout", "-f", "--detach", "v1"]);
}

#[test]
fn discarding_changes_leaves_a_file_nothing_tracks_in_the_way() {
    for args in [
        &["switch", "--discard-changes", "side"][..],
        &["switch", "--no-progress", "--discard-changes", "side"],
    ] {
        let pair = apart();
        dirty(&pair);
        pair.exact(args, 128);
        same_after(&pair, args);
    }
    let pair = apart();
    pair.write("a", "staged\n");
    pair.both(&["add", "a"]);
    pair.write("b", "unstaged\n");
    pair.exact(&["switch", "--discard-changes", "side"], 0);
    same_after(&pair, &["switch", "--discard-changes", "side"]);
}

#[test]
fn a_detached_head_left_by_force_says_what_it_leaves_behind() {
    let pair = apart();
    pair.both(&["checkout", "-q", "--detach", "v1"]);
    pair.write("a", "d\n");
    pair.commit_all_at("d1", 1_700_000_030);
    dirty(&pair);
    pair.exact(&["checkout", "-f", "main"], 0);
    same_after(&pair, &["checkout", "-f", "main"]);
}

/// The pair with `args` stopped on a conflict in both.
pub(super) fn stopped(args: &[&str]) -> Pair {
    let pair = apart();
    if args[0] == "revert" {
        // s1 is reverted on main, whose a is not s1's
        pair.both(&["switch", "-q", "side"]);
        pair.write("a", "t\n");
        pair.commit_all_at("s2", 1_700_000_030);
        pair.both(&["switch", "-q", "main"]);
    }
    if args[0] == "rebase" {
        pair.both(&["switch", "-q", "side"]);
    }
    let (a, g) = pair.run(args);
    assert_eq!(
        (a.status.code(), g.status.code()),
        (Some(1), Some(1)),
        "{args:?}"
    );
    pair
}

#[test]
fn a_forced_checkout_gives_up_a_merge_a_pick_or_a_revert() {
    let cases: [(&[&str], &[&str]); 4] = [
        (&["merge", "side"], &["checkout", "-f", "side"]),
        (&["merge", "side"], &["checkout", "-f", "main"]),
        (&["cherry-pick", "side"], &["checkout", "-f", "side"]),
        (
            &["revert", "--no-edit", "side~1"],
            &["checkout", "-f", "side"],
        ),
    ];
    for (stop, args) in cases {
        let pair = stopped(stop);
        pair.exact(args, 0);
        pair.assert_same_state();
        pair.same(&["status", "--short"]);
        if stop[0] == "merge" {
            assert_eq!(messages(&pair), [false; 2], "{args:?}");
        }
        if args[2] != "main" {
            assert_eq!(last_logged(&pair.alt), last_logged(&pair.git), "{stop:?}");
        }
        // nothing is under way after it
        let (a, g) = pair.run(&["merge", "--abort"]);
        assert_eq!(a.status.code(), g.status.code(), "{stop:?}");
    }
}

#[test]
fn a_forced_checkout_leaves_a_rebase_under_way() {
    let pair = stopped(&["rebase", "main"]);
    pair.exact(&["checkout", "-f", "main"], 0);
    pair.assert_same_state();
    pair.same(&["status", "--short"]);
    // what the two say of an abort differs whatever came before it
    let (a, g) = pair.run(&["rebase", "--abort"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    same_after(&pair, &["rebase", "--abort"]);
}

#[test]
fn a_rebase_aborted_after_checking_out_its_start_can_start_again() {
    for detached in [false, true] {
        let pair = apart();
        pair.both(&["checkout", "-q", "side"]);
        if detached {
            pair.both(&["checkout", "-q", "--detach", "side"]);
        }
        assert_rebase_stops(&pair);
        let mut checkout = vec!["checkout", "-q", "-f"];
        if detached {
            checkout.push("--detach");
        }
        checkout.push("side");
        pair.both(&checkout);
        pair.both(&["rebase", "--abort"]);
        pair.assert_same_state();
        assert_rebase_stops(&pair);
    }
}

fn assert_rebase_stops(pair: &Pair) {
    let (alt, git) = pair.run(&["rebase", "main"]);
    assert_eq!(git.status.code(), Some(1));
    assert_eq!(
        alt.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&alt.stderr)
    );
}

#[test]
fn quitting_a_rebase_after_a_forced_checkout_keeps_the_checkout() {
    for target in ["main", "side", "v1"] {
        let pair = stopped(&["rebase", "main"]);
        pair.both(&["checkout", "-q", "-f", target]);
        let state = std::fs::read(pair.alt.join(".alt/REBASE_STATE")).unwrap();
        pair.both(&["rebase", "--quit"]);
        pair.assert_same_state();
        pair.same(&["rev-parse", "--abbrev-ref", "HEAD"]);
        assert!(!pair.alt.join(".alt/REBASE_STATE").exists());
        ok(alt(&pair.alt, &["undo"]));
        assert_eq!(
            std::fs::read(pair.alt.join(".alt/REBASE_STATE")).unwrap(),
            state
        );
        ok(alt(&pair.alt, &["rebase", "--quit"]));
    }
}

#[test]
#[cfg(debug_assertions)]
fn aborting_a_rebase_after_a_forced_checkout_can_be_recovered() {
    let pair = stopped(&["rebase", "main"]);
    pair.both(&["checkout", "-q", "-f", "side"]);
    let state_file = pair.alt.join(".alt/REBASE_STATE");
    let state = std::fs::read(&state_file).unwrap();
    let listing = crate::scene::Scene::new();
    let points = listing.path().join("points");
    let abort = |at: &str| {
        crate::alt_command()
            .env("ALT_NO_DAEMON", "1")
            .env("ALT_CRASH_POINT", at)
            .current_dir(&pair.alt)
            .args(["rebase", "--abort"])
            .output()
            .unwrap()
    };
    ok(abort(&format!("list:{}", points.display())));
    ok(alt(&pair.alt, &["undo"]));
    assert_eq!(std::fs::read(&state_file).unwrap(), state);
    let point = std::fs::read_to_string(points)
        .unwrap()
        .lines()
        .position(|name| name == "ref-transaction:after")
        .unwrap()
        + 1;
    assert_eq!(abort(&point.to_string()).status.code(), None);
    let pending = crate::step_stuck::pending(&pair.alt);
    let step = pending.first().expect("the interrupted step is pending");
    ok(alt(&pair.alt, &["operation", "recover", step]));
    assert!(crate::step_stuck::pending(&pair.alt).is_empty());
    assert!(!state_file.exists());
    assert_eq!(
        ok(alt(&pair.alt, &["rev-parse", "--abbrev-ref", "HEAD"])),
        "side\n"
    );
    ok(alt(&pair.alt, &["undo"]));
    assert_eq!(std::fs::read(&state_file).unwrap(), state);
}

#[test]
fn a_forced_switch_is_refused_while_anything_is_under_way() {
    let cases: [(&[&str], &[&str]); 5] = [
        (&["merge", "side"], &["switch", "--discard-changes", "side"]),
        (&["merge", "side"], &["switch", "-f", "--detach", "v1"]),
        (&["cherry-pick", "side"], &["switch", "-f", "side"]),
        (
            &["revert", "--no-edit", "side~1"],
            &["switch", "-f", "side"],
        ),
        (&["rebase", "main"], &["switch", "-f", "--detach", "v1"]),
    ];
    for (stop, args) in cases {
        let pair = stopped(stop);
        let before = ok(alt(&pair.alt, &["status", "--short"]));
        pair.exact(args, 128);
        assert_eq!(ok(alt(&pair.alt, &["status", "--short"])), before);
    }
}

#[test]
fn a_checkout_without_force_ends_a_merge_once_nothing_is_in_conflict() {
    // with a in conflict each is refused, and names it on stdout
    let moves: [&[&str]; 5] = [
        &["checkout", "side"],
        &["checkout", "-q", "side"],
        &["checkout", "--detach", "v1"],
        &["checkout", "v1"],
        &["checkout", "HEAD"],
    ];
    for args in moves {
        let pair = stopped(&["merge", "side"]);
        assert_eq!(pair.exact(args, 1), "a: needs merge\n", "{args:?}");
        same_after(&pair, args);
        assert_eq!(messages(&pair), [true; 2], "{args:?}");
    }
    // a resolved, the checkout is done and the merge is no longer under way
    for args in moves {
        let pair = stopped(&["merge", "side"]);
        pair.write("a", "2\n");
        pair.both(&["add", "a"]);
        assert_eq!(messages(&pair), [true; 2], "{args:?}");
        pair.exact(args, 0);
        same_after(&pair, args);
        // the message of the merge goes with it
        assert_eq!(messages(&pair), [false; 2], "{args:?}");
        let (a, g) = pair.run(&["merge", "--abort"]);
        assert_eq!(a.status.code(), g.status.code(), "{args:?}");
    }
}
