//! `alt merge-base` and `alt symbolic-ref` beside git's.

use crate::like_git::{Pair, alt, fails};
use crate::twin::history;

#[test]
fn the_best_common_ancestor_is_the_one_git_finds() {
    let pair = history();
    let fork = pair.same(&["rev-parse", "main~4"]);
    assert_eq!(pair.same(&["merge-base", "main~3", "side"]), fork);
    assert_eq!(pair.same(&["merge-base", "side", "main~3"]), fork);
    let side = pair.same(&["rev-parse", "side"]);
    assert_eq!(pair.same(&["merge-base", "side", "HEAD"]), side);
    assert_eq!(pair.same(&["merge-base", "main", "v1"]), side);
    assert_eq!(pair.same(&["merge-base", "--all", "main", "side"]), side);
    assert_eq!(pair.same(&["merge-base", "-a", "ann", "side"]), fork);
    assert_eq!(
        pair.same(&["merge-base", "main", "main"]),
        pair.same(&["rev-parse", "main"])
    );
    // against a merge of the others
    pair.same(&["merge-base", "main~3", "side", "main~4"]);
    pair.same(&["merge-base", "side~1", "main~3", "side"]);
}

#[test]
fn whether_a_commit_leads_to_another_is_the_status() {
    let pair = history();
    let leads = |old: &str, new: &str, code: i32| {
        let (a, g) = pair.run(&["merge-base", "--is-ancestor", old, new]);
        assert_eq!(a.status.code(), Some(code), "{old} {new}");
        assert_eq!(g.status.code(), Some(code), "{old} {new}");
        assert!(a.stdout.is_empty() && g.stdout.is_empty());
        // status 1 is an answer, not a failure: nothing is said
        if code < 2 {
            assert!(
                a.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&a.stderr)
            );
        }
    };
    leads("main~4", "main", 0);
    leads("side", "main", 0);
    leads("side", "main~2^2", 0);
    leads("main", "main", 0);
    leads("v1", "HEAD", 0);
    leads("main~3", "side", 1);
    leads("main", "main~1", 1);
    leads("side", "main~3", 1);
    let said = pair.same_failure(&["merge-base", "--is-ancestor", "abcdef1", "HEAD"], 128);
    assert_eq!(said, "fatal: Not a valid object name abcdef1\n");
    pair.same_failure(&["merge-base", "nosuch", "HEAD"], 128);
    fails(alt(&pair.alt, &["merge-base", "main"]), 129);
}

#[test]
fn the_branch_head_names_is_printed_and_another_ref_is_none() {
    let pair = history();
    assert_eq!(pair.same(&["symbolic-ref", "HEAD"]), "refs/heads/main\n");
    assert_eq!(pair.same(&["symbolic-ref", "--short", "HEAD"]), "main\n");
    assert_eq!(
        pair.same(&["symbolic-ref", "--short", "-q", "HEAD"]),
        "main\n"
    );
    pair.both(&["switch", "side"]);
    assert_eq!(
        pair.same(&["symbolic-ref", "--short", "-q", "HEAD"]),
        "side\n"
    );
    let said = pair.same_failure(&["symbolic-ref", "refs/heads/main"], 128);
    assert_eq!(said, "fatal: ref refs/heads/main is not a symbolic ref\n");
    let (a, g) = pair.run(&["symbolic-ref", "-q", "refs/heads/main"]);
    assert_eq!(
        (a.status.code(), a.stdout, a.stderr),
        (Some(1), Vec::new(), Vec::new())
    );
    assert_eq!(
        (g.status.code(), g.stdout, g.stderr),
        (Some(1), Vec::new(), Vec::new())
    );
}

/// Two branches that each merged the other as it was before: both of the
/// commits they had then are best common ancestors, made in one second.
fn crossed(told: &str) -> Pair {
    let pair = Pair::new();
    pair.write("base", told);
    pair.commit_all_at("base", 1_700_000_001);
    for side in ["one", "other"] {
        pair.both(&["switch", "-c", side, "main"]);
        pair.write(side, told);
        pair.commit_all_at(side, 1_700_000_002);
        pair.both(&["branch", &format!("{side}-before")]);
    }
    pair.merge_at("one-before", 1_700_000_003);
    pair.both(&["switch", "one"]);
    pair.merge_at("other-before", 1_700_000_003);
    pair
}

#[test]
fn common_ancestors_of_one_second_are_in_the_order_git_finds_them_in() {
    let mut orders = std::collections::BTreeSet::new();
    for told in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        let pair = crossed(told);
        let first = pair.same(&["merge-base", "one", "other"]);
        pair.same(&["merge-base", "other", "one"]);
        let all = pair.same(&["merge-base", "--all", "one", "other"]);
        pair.same(&["merge-base", "--all", "other", "one"]);
        assert_eq!(all.lines().count(), 2, "{all}");
        let mut sorted: Vec<&str> = all.lines().collect();
        sorted.sort();
        orders.insert(sorted[0] == first.trim());
    }
    // the order is no order of the ids: either of the two comes first
    assert_eq!(orders.len(), 2);
}
