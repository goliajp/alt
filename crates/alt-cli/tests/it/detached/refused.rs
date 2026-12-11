//! What `checkout` and `switch` refuse of a detached HEAD, in git's
//! words, leaving HEAD where it was.

use super::{Both, ended};
use crate::like_git::{Pair, alt, git};

#[test]
fn switch_wants_a_branch_where_a_commit_is_named() {
    let both = Both::new();
    for args in [
        &["switch", "HEAD~1"][..],
        &["switch", "v2"],
        &["switch", "origin/main"],
        &["switch", "origin"],
        &["switch", "HEAD"],
        &["switch", "nosuch"],
        &["switch", "--detach", "nosuch"],
        &["switch", "--detach", "-c", "x"],
        &["switch", "v1^{tree}"],
        &["switch", "--detach", "v1^{tree}"],
        &["switch"],
    ] {
        both.exact(args, 128);
    }
    ok_config(&both, "advice.suggestDetachingHead", "false");
    let (a, g) = (
        alt(&both.alt, &["switch", "HEAD~1"]),
        git(
            &both.git,
            &[
                "-c",
                "advice.suggestDetachingHead=false",
                "switch",
                "HEAD~1",
            ],
        ),
    );
    assert_eq!(ended(&a), ended(&g));
    ok_config(&both, "advice.suggestDetachingHead", "true");
    // `-` where HEAD was detached: the commit, by its full id
    both.both(&["checkout", "v1"]);
    both.both(&["checkout", "main"]);
    both.exact(&["switch", "-"], 128);
    both.exact(&["switch", "--detach", "HEAD"], 0);
    both.exact(&["switch", "HEAD"], 128);
}

#[test]
fn checkout_refuses_what_git_refuses() {
    let both = Both::new();
    for args in [
        &["checkout", "--detach", "-b", "x"][..],
        &["checkout", "--detach", "v1", "f"],
        &["checkout", "--detach", "nosuch"],
        &["checkout", "--detach", "nosuch", "--"],
        &["checkout", "--detach", "v1", "--", "f"],
        &["checkout", "v1^{tree}"],
    ] {
        both.exact(args, 128);
    }
    // a change that a checkout would write over
    both.both(&["checkout", "v1"]);
    for root in [&both.alt, &both.git] {
        std::fs::write(root.join("a"), "changed\n").unwrap();
    }
    both.exact(&["checkout", "main"], 1);
    both.exact(&["checkout", "v2"], 1);
}

#[test]
fn a_branch_yet_to_be_born_has_no_commit_to_detach_at() {
    let pair = Pair::new();
    for args in [
        &["checkout", "--detach"][..],
        &["switch", "--detach"],
        &["switch", "--detach", "main"],
    ] {
        let (a, g) = pair.run(args);
        assert_eq!(ended(&a), ended(&g), "{args:?}");
        assert_eq!(a.status.code(), Some(128), "{args:?}");
    }
}

fn ok_config(both: &Both, key: &str, value: &str) {
    crate::like_git::ok(alt(&both.alt, &["config", key, value]));
}
