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
    assert_eq!(pair.exact(&["log", "--format=%H %s"], 0).lines().count(), 3);
    pair.exact(&["status", "--porcelain"], 0);
}

/// A commit that fails after `-a` has staged what changed leaves the
/// index as it was before, as git's does: refused for its author in
/// both, and by the guard of a flow branch in alt.
#[test]
fn a_commit_a_that_fails_leaves_the_index_as_it_was() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.write("b", "b\n");
    pair.commit_all_at("first", 1_700_000_001);
    pair.write("a", "a2\n");
    pair.write("b", "b2\n");
    pair.both(&["add", "b"]);
    pair.exact(&["commit", "-a", "-m", "second", "--author", "nobody"], 128);
    assert_eq!(pair.exact(&["status", "--porcelain"], 0), " M a\nM  b\n");
    pair.exact(&["ls-files", "-s"], 0);

    crate::like_git::ok(crate::like_git::alt(&pair.alt, &["flow", "init"]));
    let refused = crate::like_git::alt(&pair.alt, &["commit", "-am", "second"]);
    let said = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(
        !refused.status.success() && said.contains("refusing to commit"),
        "{said}"
    );
    let status = crate::like_git::ok(crate::like_git::alt(&pair.alt, &["status", "--porcelain"]));
    assert_eq!(status, " M a\nM  b\n");
}

/// A commit `-a` makes stays made with the index it was made of where
/// what follows it fails: here the signing of its operation, whose log
/// cannot be written.
#[test]
fn a_commit_a_that_fails_once_made_keeps_the_index_it_was_made_of() {
    use crate::like_git::{alt, ok};
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    ok(alt(&pair.alt, &["identity", "init", "p"]));
    let alt_dir = pair.alt.join(".alt");
    std::fs::write(alt_dir.join("sign-policy"), "enabled=true\nprincipal=p\n").unwrap();
    std::fs::create_dir_all(alt_dir.join("oplog/sigs.log")).unwrap();
    pair.write("a", "a2\n");
    let failed = alt(&pair.alt, &["commit", "-am", "second"]);
    assert!(!failed.status.success());
    let subject = ok(alt(&pair.alt, &["log", "-1", "--format=%s"]));
    assert_eq!(subject, "second\n");
    assert_eq!(ok(alt(&pair.alt, &["status", "--porcelain"])), "");
}
