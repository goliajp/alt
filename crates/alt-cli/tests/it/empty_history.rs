//! A command that names `HEAD` in a repository with no commit yet, beside
//! git: what it says depends on whether `HEAD` was written.

use crate::like_git::Pair;

#[test]
fn a_head_that_is_written_is_unknown_and_one_that_is_not_has_no_commits() {
    let pair = Pair::new();
    let unknown = |rev: &str| {
        format!(
            "fatal: ambiguous argument '{rev}': unknown revision or path not in the working tree.\n\
             Use '--' to separate paths from revisions, like this:\n\
             'git <command> [<revision>...] -- [<file>...]'\n"
        )
    };
    let written: [&[&str]; 5] = [
        &["log", "-1", "--format=%ct", "HEAD"],
        &["log", "HEAD"],
        &["show", "HEAD"],
        &["show", "nowhere"],
        &["log", "-1", "--format=%ct", "HEAD~1"],
    ];
    for args in written {
        let rev = args.last().unwrap();
        assert_eq!(pair.same_failure(args, 128), unknown(rev), "{args:?}");
    }
    let none = "fatal: your current branch 'main' does not have any commits yet\n";
    for args in [&["log"][..], &["log", "-1", "--format=%ct"], &["show"]] {
        assert_eq!(pair.same_failure(args, 128), none, "{args:?}");
    }
    // paths alone name no revision, so the history has not begun either
    pair.write("a", "a\n");
    let paths: [&[&str]; 4] = [
        &["log", "--", "a"],
        &["log", "a"],
        &["log", "--", "nowhere"],
        &["log", "-1", "--format=%ct", "--", "a"],
    ];
    for args in paths {
        assert_eq!(pair.same_failure(args, 128), none, "{args:?}");
    }
    assert_eq!(
        pair.same_failure(&["log", "nowhere"], 128),
        unknown("nowhere")
    );
    assert_eq!(
        pair.same_failure(&["log", "HEAD", "--", "a"], 128),
        "fatal: bad revision 'HEAD'\n"
    );
    // and once there is one, a name that is not there is unknown as well
    pair.write("a", "a\n");
    pair.commit_all("c1");
    assert_eq!(
        pair.same_failure(&["show", "nowhere"], 128),
        unknown("nowhere")
    );
}
