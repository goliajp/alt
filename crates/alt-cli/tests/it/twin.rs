//! Histories the tests of the plumbing commands lay beside git's.

use crate::like_git::{Pair, SIGNING, ok};

/// Stages everything and commits it in both, the author's date and the
/// committer's each as given: seconds and a zone.
pub fn commit_dated(pair: &Pair, message: &str, author: &str, committer: &str) {
    pair.both(&["add", "-A"]);
    let dated = [
        ("GIT_AUTHOR_DATE", author),
        ("GIT_COMMITTER_DATE", committer),
    ];
    let mut alt = crate::alt_command();
    alt.current_dir(&pair.alt)
        .envs(SIGNING)
        .envs(dated)
        .env("ALT_NO_DAEMON", "1")
        .env("ALT_PROTECTED_OVERRIDE", "1")
        .args(["commit", "-m", message]);
    ok(alt.output().unwrap());
    let mut git = alt_testutil::git_command();
    git.current_dir(&pair.git)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .envs(SIGNING)
        .envs(dated)
        .args(["commit", "-q", "-m", message]);
    ok(git.output().unwrap());
}

/// `main` with a merge of `side` in it and two commits after the merge:
///
/// ```text
/// c1 - c2 - c3 ------- merge - c4 - c5      main
///        \            /
///         s1 - s2 ---                       side, tags `v1` (s2) and `ann` (annotated, c3)
/// ```
///
/// c2 has a body, c3 renames a file, s1 carries a trailer, and the dates
/// of c2 are in zones east and west of UTC.
pub fn history() -> Pair {
    let pair = Pair::new();
    pair.write("a", "one\n");
    pair.write("d/x", "x\nx\nx\n");
    pair.commit_all_at("feat: first", 1_700_000_001);
    pair.write("a", "one\ntwo\n");
    let message = "fix: second\nline\n\nbody one\n\nbody two";
    commit_dated(&pair, message, "1700000002 +0900", "1700000003 -0330");
    pair.both(&["branch", "side"]);
    pair.write("a", "one\ntwo\nthree\n");
    pair.both(&["mv", "d/x", "d/y"]);
    pair.commit_all_at("refactor: third", 1_700_000_004);
    let annotated = pair.run(&["tag", "-a", "-m", "annotated", "ann"]);
    ok(annotated.0);
    ok(annotated.1);
    pair.both(&["switch", "side"]);
    pair.write("s", "s\n");
    pair.commit_all_at("feat: worker\n\nAgent-Origin: w-1", 1_700_000_005);
    pair.write("t", "t\n");
    pair.commit_all_at("feat: lane work", 1_700_000_006);
    pair.both(&["tag", "v1"]);
    pair.both(&["switch", "main"]);
    pair.merge_at("side", 1_700_000_007);
    pair.write("a", "one\ntwo\nthree\nfour\n");
    pair.commit_all_at("feat: fourth", 1_700_000_008);
    pair.write("b", "b\n");
    pair.commit_all_at("feat: fifth", 1_700_000_009);
    pair
}

/// A second working tree on `side` beside each of the pair: a workspace
/// `wt` of the alt repository and a worktree of the git one.
pub fn second_tree(pair: &Pair) -> (std::path::PathBuf, std::path::PathBuf) {
    second_tree_on(pair, "side")
}

/// [`second_tree`] on `branch`.
pub fn second_tree_on(pair: &Pair, branch: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let beside = |root: &std::path::Path| {
        let mut name = root.file_name().unwrap().to_owned();
        name.push(".wt");
        root.with_file_name(name)
    };
    let (a, g) = (beside(&pair.alt), beside(&pair.git));
    let add = ["workspace", "add", "wt", a.to_str().unwrap(), branch];
    ok(crate::like_git::alt(&pair.alt, &add));
    let add = ["worktree", "add", "-q", g.to_str().unwrap(), branch];
    ok(crate::like_git::git(&pair.git, &add));
    (a, g)
}

/// What a command said of where things are, with the names that differ
/// between the two kinds of repository made one: the directory of the
/// pair, `.git` for `.alt`, and git's name for the second tree.
pub fn placed(pair: &Pair, said: &str) -> String {
    let root = |path: &std::path::Path| path.to_str().unwrap().to_owned();
    said.replace(&root(&pair.alt), "<repo>")
        .replace(&root(&pair.git), "<repo>")
        .replace(".alt/workspaces/wt", ".git/worktrees/git.wt")
        .replace(".alt", ".git")
        .replace("../alt", "../git")
}

/// The place of `tree`, a workspace of the alt repository of `pair`, given
/// to the workspace `named` of another repository, with a new file staged
/// in it; the other repository.
pub fn given_to_another(pair: &Pair, tree: &std::path::Path, named: &str) -> std::path::PathBuf {
    let scene = std::fs::canonicalize(pair.alt.parent().unwrap()).unwrap();
    std::fs::remove_dir_all(tree).unwrap();
    ok(crate::like_git::alt(
        &scene,
        &["clone", "-q", "alt", "other"],
    ));
    let other = scene.join("other");
    ok(crate::like_git::alt(&other, &["branch", "x"]));
    let add = ["workspace", "add", named, tree.to_str().unwrap(), "x"];
    ok(crate::like_git::alt(&other, &add));
    std::fs::write(tree.join("new"), "new\n").unwrap();
    ok(crate::like_git::alt(tree, &["add", "new"]));
    other
}
