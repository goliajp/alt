//! `alt branch --track`, `-t` and `--no-track` beside git's: what the new
//! branch follows, and what is refused.

use crate::like_git::{alt, fails, git, ok};
use crate::push_forms::served;

#[test]
fn branch_track_follows_what_git_has_it_follow() {
    let s = served();
    let pair = &s.pair;
    for (args, said) in [
        (
            &["branch", "--track", "tr", "origin/main"][..],
            "branch 'tr' set up to track 'origin/main'.\n",
        ),
        (
            &["branch", "-t", "tr2", "origin/main"],
            "branch 'tr2' set up to track 'origin/main'.\n",
        ),
        (
            &["branch", "--track", "tr3", "main"],
            "branch 'tr3' set up to track 'main'.\n",
        ),
        (
            &["branch", "--track=direct", "tr4", "origin/main"],
            "branch 'tr4' set up to track 'origin/main'.\n",
        ),
        (
            &["branch", "--track", "tr5"],
            "branch 'tr5' set up to track 'main'.\n",
        ),
        (
            &["branch", "--track", "tr6", "HEAD"],
            "branch 'tr6' set up to track 'main'.\n",
        ),
        (&["branch", "--no-track", "nt", "origin/main"], ""),
        (
            &["branch", "--track=inherit", "in", "tr"],
            "branch 'in' set up to track 'origin/main'.\n",
        ),
        (
            &["branch", "-f", "--track", "nt", "origin/main"],
            "branch 'nt' set up to track 'origin/main'.\n",
        ),
        (&["branch", "plain"], ""),
    ] {
        assert_eq!(pair.exact(args, 0), said, "{args:?}");
    }
    for args in [
        &["branch", "--track", "x1", "v1"][..],
        &["branch", "--track", "x2", "HEAD~0"],
    ] {
        pair.exact(args, 128);
    }
    let said = fails(alt(&pair.alt, &["branch", "-t", "x3", "v-nope"]), 128);
    let git_said = fails(git(&pair.git, &["branch", "-t", "x3", "v-nope"]), 128);
    let first = |text: &str| text.lines().next().unwrap_or_default().to_owned();
    assert_eq!(first(&said), first(&git_said));
    assert_eq!(
        first(&said),
        "fatal: the requested upstream branch 'v-nope' does not exist"
    );
    pair.exact(&["branch", "--track=bad", "x4"], 129);
    pair.exact(&["branch", "-vv"], 0);
    for name in ["tr", "tr3", "tr5", "in", "nt"] {
        let args = ["rev-parse", "--abbrev-ref", &format!("{name}@{{u}}")];
        assert_eq!(
            ok(alt(&pair.alt, &args)),
            ok(git(&pair.git, &args)),
            "{name}"
        );
    }
    pair.exact(&["rev-parse", "plain@{u}"], 128);
}
