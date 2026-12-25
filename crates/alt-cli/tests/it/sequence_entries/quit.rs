//! A rebase forgotten, beside git's: HEAD stays where the rebase got
//! to, on no branch, with the index and the files as they are, and the
//! branch where it was; nothing is said, and HEAD's log keeps no line of
//! it.

use crate::like_git::{Pair, alt, git, ok};

/// `topic` two commits past `base`, with `main` one past it.
fn topic() -> Pair {
    let pair = Pair::new();
    pair.write("f", "base\n");
    pair.write("other", "base\n");
    pair.commit_all("base");
    pair.both(&["switch", "-c", "topic"]);
    pair.write("f", "t1\n");
    pair.commit_all("t1");
    pair.write("other", "t2\n");
    pair.commit_all("t2");
    pair.both(&["switch", "main"]);
    pair.write("m", "m\n");
    pair.commit_all("m");
    pair.both(&["switch", "topic"]);
    pair
}

/// The reads of HEAD after the rebase is forgotten are alike in both,
/// HEAD's log among them where `logged`.
fn forgotten_alike(pair: &Pair, logged: bool) {
    let tip = ok(git(&pair.git, &["rev-parse", "topic"]));
    pair.exact(&["rebase", "--quit"], 0);
    let mut reads = vec![
        &["status"][..],
        &["branch"],
        &["rev-parse", "HEAD"],
        &["rev-parse", "--abbrev-ref", "HEAD"],
    ];
    if logged {
        reads.push(&["reflog", "-n", "3"]);
    }
    for args in reads {
        pair.same(args);
    }
    assert_eq!(ok(alt(&pair.alt, &["rev-parse", "topic"])), tip);
    pair.assert_same_state();
}

#[test]
fn a_rebase_forgotten_midway_leaves_head_where_it_got_to() {
    let pair = topic();
    let (a, g) = pair.run(&["rebase", "-x", "test -f ok", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    forgotten_alike(&pair, true);
}

#[test]
fn a_rebase_forgotten_where_it_began_leaves_head_on_the_commit_of_its_branch() {
    // one commit, replayed onto the commit it was made on: stopped
    // after it, HEAD is at the branch, detached; git begins the rebase
    // past the commit, where alt logs it replayed
    let pair = Pair::new();
    pair.write("f", "base\n");
    pair.commit_all("base");
    pair.both(&["switch", "-c", "topic"]);
    pair.write("f", "t1\n");
    pair.commit_all("t1");
    let (a, g) = pair.run(&["rebase", "-x", "test -f ok", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    forgotten_alike(&pair, false);
}
