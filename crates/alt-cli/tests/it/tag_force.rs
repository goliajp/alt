//! `alt tag -f` beside git's: a tag of a name that is there is refused
//! without it, and with it put where it is asked, saying where it was.

use crate::like_git::Pair;

#[test]
fn tag_f_moves_a_tag_and_says_where_it_was_as_git_says_it() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    pair.both(&["tag", "v1"]);
    pair.write("a", "b\n");
    pair.commit_all_at("second", 1_700_000_002);
    pair.exact(&["tag", "v1"], 128);
    let moved = pair.exact(&["tag", "-f", "v1"], 0);
    assert!(moved.starts_with("Updated tag 'v1' (was "), "{moved}");
    // where it is already: nothing said
    assert_eq!(pair.exact(&["tag", "-f", "v1"], 0), "");
    pair.exact(&["rev-parse", "v1"], 0);
    // a tag object in its place, and back to the first commit
    let made = pair.exact(&["tag", "-f", "-a", "v1", "-m", "one"], 0);
    assert!(made.starts_with("Updated tag 'v1' (was "), "{made}");
    pair.exact(&["tag", "--force", "v1", "HEAD~1"], 0);
    pair.exact(&["rev-parse", "v1"], 0);
}
