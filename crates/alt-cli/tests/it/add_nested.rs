//! `alt add .` over a directory the index knows nothing in that holds an
//! alt repository of its own, beside `git add .` over one holding a git
//! repository: it is staged as a submodule at the commit it has, and
//! one with no commit fails the add.

use crate::like_git::{Pair, alt, fails, git, ok, told};

/// A repository of each kind at `dir` in each of `pair`, with a commit
/// of the same file where `committed`.
fn nested(pair: &Pair, dir: &str, committed: bool) {
    ok(alt(&pair.alt, &["init", dir]));
    ok(git(&pair.git, &["init", "-q", "-b", "main", dir]));
    if !committed {
        return;
    }
    let (inner, git_inner) = (pair.alt.join(dir), pair.git.join(dir));
    std::fs::write(inner.join("x"), "x\n").unwrap();
    std::fs::write(git_inner.join("x"), "x\n").unwrap();
    ok(alt(&inner, &["add", "x"]));
    ok(alt(&inner, &["commit", "-m", "inner"]));
    ok(git(&git_inner, &["add", "x"]));
    ok(git(&git_inner, &["commit", "-q", "-m", "inner"]));
}

#[test]
fn a_nested_repository_is_staged_at_its_commit_as_git_stages_one() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    nested(&pair, "d/inner", true);
    pair.write("d/y", "y\n");
    let (a, g) = pair.run(&["add", "."]);
    let (said, git_said) = (fails(a, 0), fails(g, 0));
    let warned = "warning: adding embedded git repository: d/inner\n";
    assert!(
        said.starts_with(warned) && git_said.starts_with(warned),
        "{said}"
    );
    let staged = pair.same(&["ls-files", "-s"]);
    assert!(staged.contains("160000 "), "{staged}");
    assert!(
        staged.contains("\td/inner\n") && !staged.contains("d/inner/x"),
        "{staged}"
    );
    pair.same(&["status", "--porcelain"]);
}

#[test]
fn a_nested_repository_with_no_commit_fails_the_add_as_git_fails_it() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    nested(&pair, "e", false);
    pair.write("f", "f\n");
    for args in [&["add", "."][..], &["add", "e"]] {
        let said = fails(alt(&pair.alt, args), 128);
        let git_said = fails(git(&pair.git, args), 128);
        assert_eq!(told(&said), git_said, "{args:?}");
        assert_eq!(
            git_said,
            "error: 'e/' does not have a commit checked out\n\
             error: unable to index file 'e/'\nfatal: adding files failed\n"
        );
    }
    pair.same(&["ls-files", "-s"]);
}
