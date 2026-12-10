//! `alt rev-parse <branch>@{u}` where the branch follows nothing, beside
//! git: refused, as scripts ask it to tell whether to `push -u`.

use crate::like_git::{alt, fails, told};
use crate::push_forms::served;

#[test]
fn the_upstream_of_a_branch_that_follows_nothing_is_refused_as_git_refuses_it() {
    let s = served();
    // the remote has `main`, and `main` here follows nothing
    for args in [
        &["rev-parse", "main@{u}"][..],
        &["rev-parse", "@{u}"],
        &["rev-parse", "--abbrev-ref", "@{upstream}"],
        &["rev-parse", "nope@{u}"],
        &["rev-parse", "--symbolic-full-name", "main@{u}"],
    ] {
        s.pair.exact(args, 128);
    }
    let said = fails(alt(&s.pair.alt, &["rev-parse", "main@{u}"]), 128);
    assert_eq!(
        told(&said),
        "fatal: no upstream configured for branch 'main'\n"
    );
    s.pair.both(&["switch", "-q", "--detach"]);
    s.pair.exact(&["rev-parse", "@{u}"], 128);
}
