//! `alt switch -q` and `alt checkout -q` beside git's: nothing said.

use crate::like_git::Pair;

#[test]
fn switch_and_checkout_say_nothing_with_q_as_git_says_nothing() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    for args in [
        &["switch", "-q", "-c", "t1"][..],
        &["switch", "-q", "main"],
        &["checkout", "-q", "t1"],
        &["checkout", "-q", "-b", "t2"],
        &["checkout", "--quiet", "main"],
        &["switch", "--quiet", "t2"],
    ] {
        assert_eq!(pair.exact(args, 0), "", "{args:?}");
    }
    pair.exact(&["switch", "-q", "nope"], 128);
    pair.exact(&["branch"], 0);
}
