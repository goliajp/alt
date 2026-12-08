//! A feature that is finished is merged with a commit of its own, as
//! `git merge --no-ff` merges it, also where the branch it lands on has
//! not moved since the feature started.

use crate::flow_tags::started;
use crate::like_git::{alt, git, heads, ok};

#[test]
fn a_feature_lands_with_a_merge_commit_where_a_fast_forward_would_do() {
    let pair = started("feature");
    ok(alt(&pair.alt, &["flow", "feature", "finish", "1.0"]));
    ok(git(&pair.git, &["switch", "-q", "develop"]));
    ok(git(&pair.git, &["merge", "-q", "--no-ff", "feature/1.0"]));
    ok(git(&pair.git, &["branch", "-q", "-D", "feature/1.0"]));
    assert_eq!(heads(&pair.alt), heads(&pair.git));
    let landed = pair.same(&["log", "-1", "--format=%P|%s", "develop"]);
    let (parents, subject) = landed.trim().split_once('|').unwrap();
    assert_eq!(parents.split(' ').count(), 2, "{landed}");
    assert_eq!(subject, "Merge branch 'feature/1.0' into develop");
    // the first parent is where develop stood
    assert_eq!(
        pair.same(&["rev-parse", "develop^1"]),
        pair.same(&["rev-parse", "main"])
    );
    assert_eq!(
        pair.same(&["rev-list", "--count", "--merges", "develop"]),
        "1\n"
    );
}
