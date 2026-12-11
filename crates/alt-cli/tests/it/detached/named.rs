//! A reset and a merge are logged by the name typed for where HEAD goes,
//! beside git: in HEAD's log and in that of the branch HEAD is on.

use super::{Both, ended};
use crate::like_git::{alt, git, ok};

/// The last line of the log of `name` in both, the same.
fn same_log(both: &Both, name: &str, after: &[&str]) {
    let log = |o| ok(o);
    let ours = log(alt(&both.alt, &["reflog", "-n", "1", name]));
    let theirs = log(git(&both.git, &["reflog", "-n", "1", name]));
    assert_eq!(ours, theirs, "{name} after {after:?}");
}

/// `args` in both succeed; HEAD's log, `branch`'s where given, and the
/// first line of `status` are the same after it.
fn logged_alike(both: &Both, args: &[&str], branch: Option<&str>) {
    let (a, g) = both.run(args);
    assert_eq!(
        (a.status.code(), g.status.code()),
        (Some(0), Some(0)),
        "{args:?}"
    );
    both.same_head(args);
    if let Some(branch) = branch {
        same_log(both, branch, args);
    }
}

/// Resets by names of every kind, and one that leaves HEAD where it is.
fn resets(both: &Both, branch: Option<&str>) {
    for args in [
        &["reset", "--hard", "v1"][..],
        &["reset", "--hard", "HEAD@{1}"],
        &["reset", "--soft", "HEAD~1"],
        &["reset", "--hard", "v2~1"],
        &["reset", "--hard"],
        &["reset"],
        &["reset", "--soft", "HEAD"],
    ] {
        let (a, g) = both.run(args);
        assert_eq!(ended(&a), ended(&g), "{args:?}");
        both.same_head(args);
        if let Some(branch) = branch {
            same_log(both, branch, args);
        }
    }
}

/// From c2, where the resets leave HEAD: a fast-forward to a tag where a
/// remote-tracking branch is at the commit too, and a merge commit with a
/// message of its own.
fn merges(both: &Both, branch: Option<&str>) {
    both.both(&["reset", "-q", "--hard", "HEAD~1"]);
    logged_alike(both, &["merge", "v2"], branch);
    both.both(&["reset", "-q", "--hard", "HEAD~1"]);
    std::fs::write(both.alt.join("m"), "m\n").unwrap();
    std::fs::write(both.git.join("m"), "m\n").unwrap();
    both.both(&["add", "m"]);
    both.both(&["commit", "-q", "-m", "m"]);
    logged_alike(both, &["merge", "--no-ff", "-m", "custom", "v2"], branch);
    let subject = |o| ok(o);
    let args = ["log", "-1", "--format=%s"];
    assert_eq!(
        subject(alt(&both.alt, &args)),
        subject(git(&both.git, &args))
    );
}

#[test]
fn a_reset_and_a_merge_on_a_branch_are_logged_by_the_name_typed() {
    let both = Both::new();
    resets(&both, Some("main"));
    merges(&both, Some("main"));
}

#[test]
fn a_reset_and_a_merge_on_a_detached_head_are_logged_by_the_name_typed() {
    let both = Both::new();
    both.both(&["checkout", "--detach"]);
    resets(&both, None);
    merges(&both, None);
}
