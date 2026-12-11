//! The tags a fetch follows: each taken with all it reaches that what
//! the fetch had does not, whatever of it is here already.

use std::path::Path;

use crate::like_git::{Pair, alt, git, ok};

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A fetch from a shallow git repository fails with the commit at the tip
/// of `side` taken and what it reaches not; once the source holds all of
/// it, a fetch of `main`, which does not reach that commit, follows the
/// tag on it with its tree and history.
#[test]
fn a_tag_followed_to_a_commit_taken_before_takes_what_it_reaches() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    pair.both(&["switch", "-c", "side"]);
    pair.write("b", "b\n");
    pair.commit_all_at("second", 1_700_000_002);
    pair.write("c", "c\n");
    pair.commit_all_at("third", 1_700_000_003);
    let dir = pair.alt.parent().unwrap();
    let url = format!("file://{}", text(&pair.git));
    let cut = [
        "clone", "-q", "--depth", "1", "--branch", "side", &url, "shallow",
    ];
    ok(git(dir, &cut));
    let shallow = dir.join("shallow");
    ok(git(&shallow, &["tag", "v"]));
    let here = dir.join("here");
    std::fs::create_dir(&here).unwrap();
    ok(alt(&here, &["init", "-q", "."]));
    ok(alt(&here, &["remote", "add", "origin", text(&shallow)]));
    let failed = alt(&here, &["fetch", "origin"]);
    assert!(!failed.status.success());
    ok(git(&shallow, &["fetch", "-q", "--unshallow"]));
    ok(git(&shallow, &["branch", "main", "side~2"]));
    let fetched = alt(&here, &["fetch", "origin", "main:refs/remotes/origin/main"]);
    let said = ok(fetched);
    assert_eq!(said, "");
    assert_eq!(ok(alt(&here, &["cat-file", "-p", "v:c"])), "c\n");
    assert_eq!(ok(alt(&here, &["cat-file", "-p", "v~1:b"])), "b\n");
}
