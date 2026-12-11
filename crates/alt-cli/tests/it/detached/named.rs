//! A reset is logged by the name typed for where HEAD goes, beside git:
//! in HEAD's log and in that of the branch HEAD is on.

use super::{Both, ended};
use crate::like_git::{alt, git, ok};

/// The last line of the log of `name` in both, the same.
fn same_log(both: &Both, name: &str, after: &[&str]) {
    let log = |o| ok(o);
    let ours = log(alt(&both.alt, &["reflog", "-n", "1", name]));
    let theirs = log(git(&both.git, &["reflog", "-n", "1", name]));
    assert_eq!(ours, theirs, "{name} after {after:?}");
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

#[test]
fn a_reset_on_a_branch_is_logged_by_the_name_typed() {
    let both = Both::new();
    resets(&both, Some("main"));
}

#[test]
fn a_reset_on_a_detached_head_is_logged_by_the_name_typed() {
    let both = Both::new();
    both.both(&["checkout", "--detach"]);
    resets(&both, None);
}
