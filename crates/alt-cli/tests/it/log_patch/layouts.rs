//! A patch after a layout of the caller's own.

/// A layout that only sets its commits apart, and one that is empty, have
/// no line of their own before a patch.
#[test]
fn a_patch_follows_a_format_that_ends_no_commit_as_in_git() {
    let pair = crate::twin::history();
    let layouts = [
        "--pretty=format:%H",
        "--pretty=format:%s%n",
        "--format=",
        "--format=%H",
        "--pretty=tformat:%s",
        "--pretty=oneline",
    ];
    for layout in layouts {
        pair.same(&["log", "-p", "-3", layout]);
        pair.same(&["log", "-p", "--cc", "-5", layout]);
        pair.same(&["show", layout, "main~1"]);
    }
}
