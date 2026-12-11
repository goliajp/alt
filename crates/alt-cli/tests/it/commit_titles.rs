//! A commit told of on one line, beside git: the first paragraph of its
//! message, its lines joined by spaces.

use crate::like_git::Pair;

/// A title of two lines.
const TITLED: &str = "line one\nline two\n\nthe body\n";

/// `first`, a commit `TITLED`, and `third` on `main`, the same in both.
fn titled() -> Pair {
    let pair = Pair::new();
    for (at, message) in ["first", TITLED, "third"].into_iter().enumerate() {
        pair.write("a", &format!("{at}\n"));
        pair.commit_all_at(message, 1_700_000_001 + at as u64);
    }
    pair.both(&["config", "advice.detachedHead", "false"]);
    pair
}

#[test]
fn a_reset_and_a_detached_head_say_the_whole_title() {
    let pair = titled();
    pair.exact(&["reset", "--hard", "HEAD~1"], 0);
    pair.exact(&["checkout", "HEAD^0"], 0);
    pair.exact(&["checkout", "HEAD~1"], 0);
    pair.exact(&["switch", "--detach", "main"], 0);
    pair.exact(&["checkout", "main"], 0);
}

#[test]
fn a_commit_left_behind_is_listed_by_its_whole_title() {
    let pair = titled();
    pair.exact(&["checkout", "-q", "HEAD~1"], 0);
    pair.write("b", "b\n");
    pair.commit_all_at(TITLED, 1_700_000_010);
    pair.exact(&["checkout", "main"], 0);
}

#[test]
fn a_stash_is_of_the_whole_title() {
    let pair = titled();
    pair.exact(&["reset", "-q", "--hard", "HEAD~1"], 0);
    pair.write("a", "changed\n");
    pair.exact(&["stash"], 0);
    pair.exact(&["stash", "list"], 0);
}
