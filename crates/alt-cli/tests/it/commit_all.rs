//! `alt commit -a` beside `git commit -a`: what changed in tracked files
//! is taken in, new files are not.

use crate::like_git::Pair;

#[test]
fn commit_a_takes_in_what_changed_in_tracked_files_as_git_does() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.write("b", "b\n");
    pair.commit_all_at("first", 1_700_000_001);
    pair.write("a", "a2\n");
    pair.remove("b");
    pair.write("new", "n\n");
    let said = pair.exact(&["commit", "-am", "second"], 0);
    assert!(
        said.contains(" 2 files changed, 1 insertion(+), 2 deletions(-)\n"),
        "{said}"
    );
    pair.exact(&["status", "--porcelain"], 0);
    pair.exact(&["ls-files", "-s"], 0);
    // nothing changed in what is tracked: refused as git refuses it
    pair.exact(&["commit", "-a", "-m", "third"], 1);
    pair.write("a", "a3\n");
    assert_eq!(pair.exact(&["commit", "-aqm", "third"], 0), "");
    assert_eq!(
        pair.exact(&["log", "--format=%H %s"], 0).lines().count(),
        3
    );
    pair.exact(&["status", "--porcelain"], 0);
}
