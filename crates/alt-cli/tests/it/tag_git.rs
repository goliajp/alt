//! `alt tag` beside git's: what making, listing and deleting a tag print.

use crate::like_git::Pair;
use crate::twin::history;

#[test]
fn a_tag_is_made_without_a_word_and_not_twice() {
    let pair = history();
    assert_eq!(pair.same(&["tag", "lane/biz/r-1"]), "");
    assert_eq!(pair.same(&["tag", "lane/biz/r-2", "HEAD"]), "");
    assert_eq!(pair.same(&["tag", "old", "main~3"]), "");
    assert_eq!(pair.same(&["tag", "-a", "-m", "words", "said"]), "");
    let said = pair.same_failure(&["tag", "lane/biz/r-2", "HEAD"], 128);
    assert_eq!(said, "fatal: tag 'lane/biz/r-2' already exists\n");
    pair.same_failure(&["tag", "-a", "-m", "again", "said"], 128);
    for tag in ["lane/biz/r-1", "lane/biz/r-2", "old", "said^{commit}"] {
        pair.same(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/tags/{tag}"),
        ]);
    }
}

#[test]
fn tags_are_listed_by_name_and_by_pattern() {
    let pair = history();
    pair.both(&["tag", "lane/biz/r-1"]);
    pair.both(&["tag", "lane/biz/r-2"]);
    pair.both(&["tag", "v10", "main~1"]);
    let all = "ann\nlane/biz/r-1\nlane/biz/r-2\nv1\nv10\n";
    assert_eq!(pair.same(&["tag"]), all);
    assert_eq!(pair.same(&["tag", "--list"]), all);
    assert_eq!(pair.same(&["tag", "-l"]), all);
    assert_eq!(
        pair.same(&["tag", "-l", "lane/*"]),
        "lane/biz/r-1\nlane/biz/r-2\n"
    );
    assert_eq!(pair.same(&["tag", "--list", "v?"]), "v1\n");
    assert_eq!(
        pair.same(&["tag", "-l", "v1", "lane*2"]),
        "lane/biz/r-2\nv1\n"
    );
    assert_eq!(pair.same(&["tag", "-l", "v[0-9]*"]), "v1\nv10\n");
    assert_eq!(
        pair.same(&["tag", "-l", "v1", "nothing", "a*", "lane/biz/r-?", "v1"]),
        "ann\nlane/biz/r-1\nlane/biz/r-2\nv1\n"
    );
    // more than a name and a commit only where the tags are listed
    let (a, _) = pair.run(&["tag", "one", "main", "more"]);
    assert_eq!(a.status.code(), Some(129));
    assert_eq!(pair.same(&["tag", "-l", "v[[:digit:]]*"]), "v1\nv10\n");
    assert_eq!(
        pair.same(&["tag", "-l", "[[:alpha:]]nn", "*[![:alnum:]]r-[[:digit:]]"]),
        "ann\nlane/biz/r-1\nlane/biz/r-2\n"
    );
    assert_eq!(pair.same(&["tag", "-l", "nothing"]), "");
}

#[test]
fn a_deleted_tag_is_named_with_what_it_was() {
    let pair = history();
    let said = pair.same(&["tag", "-d", "v1"]);
    assert!(said.starts_with("Deleted tag 'v1' (was "), "{said}");
    assert!(
        pair.same(&["tag", "-d", "ann"])
            .starts_with("Deleted tag 'ann' (was ")
    );
    assert_eq!(pair.same(&["tag"]), "");
    let (a, g) = pair.run(&["tag", "-d", "v1"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
}

#[test]
fn a_tag_of_what_names_nothing_is_refused_as_git_refuses_it() {
    let pair = history();
    let said = pair.same_failure(&["tag", "x", "nosuch"], 128);
    assert_eq!(said, "fatal: Failed to resolve 'nosuch' as a valid ref.\n");
    pair.same_failure(&["tag", "-a", "-m", "words", "x", "nosuch"], 128);
    // a branch without a commit has nothing to tag
    let empty = Pair::new();
    let said = empty.same_failure(&["tag", "x"], 128);
    assert_eq!(said, "fatal: Failed to resolve 'HEAD' as a valid ref.\n");
    empty.same_failure(&["tag", "-a", "-m", "words", "x"], 128);
    assert_eq!(empty.same(&["tag"]), "");
}
