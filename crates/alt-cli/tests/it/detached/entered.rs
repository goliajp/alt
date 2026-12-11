//! HEAD detached by `checkout` and `switch` as git detaches it: what is
//! said, and what HEAD's log is given.

use super::Both;
use crate::like_git::{alt, git, ok};

#[test]
fn each_way_in_says_and_logs_what_git_does() {
    let both = Both::new();
    both.advise(true);
    // on a branch, with the advice: the note, then where HEAD is
    both.exact(&["checkout", "HEAD~1"], 0);
    both.both(&["checkout", "main"]);
    both.exact(&["checkout", "v1"], 0);
    // detached already: where HEAD was, and no note
    both.exact(&["checkout", "v2"], 0);
    // at the commit already: nothing logged, so status still names v2,
    // and nothing is written to the operation log either
    let ops = ok(alt(&both.alt, &["op-log"]));
    both.exact(&["checkout", "origin/main"], 0);
    assert_eq!(ok(alt(&both.alt, &["op-log"])), ops);
    both.both(&["checkout", "main"]);
    // --detach gives no note
    both.exact(&["checkout", "--detach"], 0);
    both.both(&["checkout", "main"]);
    both.exact(&["checkout", "--detach", "main"], 0);
    let ops = ok(alt(&both.alt, &["op-log"]));
    both.exact(&["checkout", "--detach"], 0);
    assert_eq!(ok(alt(&both.alt, &["op-log"])), ops);
    both.both(&["checkout", "v2"]);
    both.exact(&["switch", "--detach", "HEAD~1"], 0);
    both.both(&["checkout", "main"]);
    both.advise(false);
    both.both(&["fetch", "origin", "old"]);
    both.exact(&["checkout", "FETCH_HEAD"], 0);
    both.both(&["checkout", "main"]);
    let short = ok(git(&both.git, &["rev-parse", "--short", "v1"]));
    both.exact(&["checkout", "-q", short.trim_end()], 0);
    both.both(&["checkout", "main"]);
    // `-` is where HEAD was, a commit here: named by its full id
    both.advise(true);
    both.exact(&["checkout", "-"], 0);
}

#[test]
fn what_is_not_committed_goes_along_and_is_listed() {
    let both = Both::new();
    for root in [&both.alt, &both.git] {
        std::fs::write(root.join("b"), "changed\n").unwrap();
    }
    both.exact(&["checkout", "v1"], 0);
    // HEAD where it is already: the change is listed all the same
    both.exact(&["checkout", "--detach"], 0);
    both.exact(&["checkout", "HEAD"], 0);
    both.exact(&["switch", "--detach", "v2"], 0);
    let status = |root| ok(alt(root, &["status", "--porcelain"]));
    assert_eq!(
        status(&both.alt),
        ok(git(&both.git, &["status", "--porcelain"]))
    );
    assert_eq!(
        std::fs::read_to_string(both.alt.join("b")).unwrap(),
        "changed\n"
    );
    // on a branch, `HEAD` named leaves HEAD on it
    both.both(&["checkout", "main"]);
    both.exact(&["checkout", "HEAD"], 0);
    both.exact(&["checkout", "@"], 0);
}

#[test]
fn quiet_says_nothing() {
    let both = Both::new();
    both.advise(true);
    for root in [&both.alt, &both.git] {
        std::fs::write(root.join("b"), "changed\n").unwrap();
    }
    both.exact(&["checkout", "-q", "v1"], 0);
    both.exact(&["switch", "-q", "--detach", "v2"], 0);
    both.exact(&["checkout", "--quiet", "--detach", "HEAD~2"], 0);
}

#[test]
fn json_names_the_commit_and_no_branch() {
    let both = Both::new();
    both.advise(true);
    let commit = ok(git(&both.git, &["rev-parse", "v1^{commit}"]));
    let detached = format!("\"branch\":null,\"commit\":\"{}\"", commit.trim_end());
    let a = alt(&both.alt, &["checkout", "v1", "--json"]);
    ok(git(&both.git, &["checkout", "-q", "v1"]));
    assert!(
        a.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&a.stderr)
    );
    let said = ok(a);
    assert!(said.contains(&detached), "{said}");
    assert!(said.contains("\"result\":\"detached\""), "{said}");
    both.same_head(&["checkout", "v1"]);
    // where HEAD is already: the same answer, and nothing logged
    let said = ok(alt(&both.alt, &["switch", "--detach", "--json"]));
    assert!(said.contains(&detached), "{said}");
    both.same_head(&["switch", "--detach"]);
}
