//! `alt rev-list` beside git's: which commits, in which order.

use crate::like_git::{alt, fails, git, ok};
use crate::twin::history;

#[test]
fn commits_are_listed_in_the_order_git_lists_them() {
    let pair = history();
    assert_eq!(pair.same(&["rev-list", "HEAD"]).lines().count(), 8);
    let listings: [&[&str]; 21] = [
        &["rev-list", "main~4..main"],
        &["rev-list", "main~4..HEAD"],
        &["rev-list", "^main~4", "main"],
        &["rev-list", "main", "^side", "^main~3"],
        &["rev-list", "side", "main~3"],
        &["rev-list", "main~3...side"],
        &["rev-list", "side..main"],
        &["rev-list", "main..side"],
        &["rev-list", "HEAD..HEAD"],
        &["rev-list", "v1"],
        &["rev-list", "ann"],
        &["rev-list", "--first-parent", "main~4..main"],
        &["rev-list", "--first-parent", "main"],
        &["rev-list", "--reverse", "main~4..main"],
        &["rev-list", "--first-parent", "--reverse", "main"],
        &["rev-list", "--parents", "main"],
        &[
            "rev-list",
            "--first-parent",
            "--reverse",
            "--parents",
            "main~4..main",
        ],
        &["rev-list", "--merges", "main"],
        &[
            "rev-list",
            "--first-parent",
            "--merges",
            "--reverse",
            "main~4..main",
        ],
        &["rev-list", "--no-merges", "main~4..main"],
        &["rev-list", "main", "--", "d"],
    ];
    for args in listings {
        pair.same(args);
    }
    let merge = pair.same(&["rev-list", "--parents", "-n", "1", "main~2"]);
    assert_eq!(merge.split(' ').count(), 3, "{merge}");
}

#[test]
fn a_count_and_a_limit_are_what_git_makes_of_them() {
    let pair = history();
    // nothing to start from, with something to leave out, is nothing
    assert_eq!(pair.same(&["rev-list", "^main"]), "");
    assert_eq!(
        pair.same(&["rev-list", "--count", "^main~2", "^side"]),
        "0\n"
    );
    assert_eq!(pair.same(&["rev-list", "--count", "main~4..main"]), "6\n");
    assert_eq!(
        pair.same(&["rev-list", "--count", "--first-parent", "main~4..main"]),
        "4\n"
    );
    // every ref is a start, and alt keeps what it records of a commit under one of its own
    let count = |args: &[&str]| ok(alt(&pair.alt, args)).trim().parse::<usize>().unwrap();
    let recorded = count(&["rev-list", "--count", "refs/notes/alt/meta"]);
    let all = count(&["rev-list", "--count", "--all"]);
    assert_eq!(
        format!("{}\n", all - recorded),
        ok(git(&pair.git, &["rev-list", "--count", "--all"]))
    );
    assert_eq!(pair.same(&["rev-list", "--count", "HEAD..HEAD"]), "0\n");
    assert_eq!(
        pair.same(&["rev-list", "-n", "2", "main"]).lines().count(),
        2
    );
    assert_eq!(pair.same(&["rev-list", "-3", "main"]).lines().count(), 3);
    assert_eq!(
        pair.same(&["rev-list", "--max-count=3", "main"])
            .lines()
            .count(),
        3
    );
    // the newest three, the oldest of them first
    pair.same(&["rev-list", "-n", "3", "--reverse", "main"]);
    assert_eq!(
        pair.same(&["rev-list", "--count", "-n", "3", "main"]),
        "3\n"
    );
}

#[test]
fn messages_are_matched_line_by_line() {
    let pair = history();
    let origin = "--grep=^Agent-Origin:";
    let without = pair.same(&[
        "rev-list",
        "--first-parent",
        "--invert-grep",
        "-E",
        origin,
        "main~4..main",
    ]);
    assert_eq!(without.lines().count(), 4);
    let lane = pair.same(&[
        "rev-list",
        "--first-parent",
        "--invert-grep",
        "-E",
        origin,
        "main~4..side",
    ]);
    assert_eq!(lane.lines().count(), 1);
    assert_eq!(
        pair.same(&["rev-list", "-E", origin, "main"])
            .lines()
            .count(),
        1
    );
    let cases: [&[&str]; 9] = [
        &["rev-list", "--grep=feat", "main"],
        &["rev-list", "--grep=^body", "main"],
        &["rev-list", "--grep=two$", "main"],
        &["rev-list", "--grep=FOURTH", "-i", "main"],
        &["rev-list", "--grep=FOURTH", "main"],
        &["rev-list", "--grep=feat: f(ou|if)", "main"],
        &[
            "rev-list",
            "-E",
            "--grep=feat: f(ou|if)",
            "--grep=third",
            "main",
        ],
        &[
            "rev-list",
            "--invert-grep",
            "--grep=feat",
            "--grep=fix",
            "main",
        ],
        &[
            "rev-list",
            "--count",
            "--invert-grep",
            "--grep=feat",
            "main",
        ],
    ];
    for args in cases {
        pair.same(args);
    }
}

#[test]
fn a_format_follows_a_line_that_names_the_commit() {
    let pair = history();
    let dated = pair.same(&[
        "rev-list",
        "--first-parent",
        "--invert-grep",
        "-E",
        "--grep=^Agent-Origin:",
        "--format=%ct",
        "main~4..HEAD",
    ]);
    assert_eq!(dated.lines().count(), 8, "{dated}");
    assert!(dated.starts_with("commit "), "{dated}");
    pair.same(&["rev-list", "--format=%h %s", "-n", "2", "main"]);
    pair.same(&["rev-list", "--pretty=format:%h", "-n", "2", "main"]);
    pair.same(&["rev-list", "--format=", "-n", "2", "main"]);
    pair.same(&["rev-list", "--pretty=oneline", "-n", "3", "main"]);
    assert_eq!(
        pair.same(&["rev-list", "--count", "--format=%h", "-n", "2", "main"]),
        "2\n"
    );
}

#[test]
fn a_revision_that_names_nothing_is_refused_as_git_refuses_it() {
    let pair = history();
    let said = pair.same_failure(&["rev-list", "nosuch..HEAD"], 128);
    assert!(
        said.starts_with("fatal: ambiguous argument 'nosuch..HEAD': unknown revision"),
        "{said}"
    );
    let said = pair.same_failure(&["rev-list", "^nosuch", "HEAD"], 128);
    assert_eq!(said, "fatal: bad revision '^nosuch'\n");
    pair.same_failure(&["rev-list", "nosuch"], 128);
    fails(alt(&pair.alt, &["rev-list"]), 129);
}
