//! A branch another working tree has checked out is not checked out in
//! a new one: `workspace add` refuses it as `git worktree add` does.

use std::path::Path;

use crate::like_git::{Pair, alt, git, ok, told};

/// What a command ended with and wrote on stderr, with the place of the
/// tree that has the branch written as `<tree>`.
fn refused(out: std::process::Output, tree: &Path) -> (Option<i32>, String, String) {
    let tree = tree.canonicalize().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    let said = told(&said).replace(tree.to_str().unwrap(), "<tree>");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    (out.status.code(), text, said)
}

#[test]
fn a_branch_checked_out_in_another_tree_is_refused_in_git_words() {
    let pair = Pair::new();
    pair.write("f", "1\n");
    pair.commit_all("base");
    pair.both(&["branch", "topic"]);
    let trees = crate::scene::Scene::new();
    let at = |side: &str, name: &str| trees.path().join(side).join(name);
    let first = (at("a", "one"), at("g", "one"));
    ok(alt(
        &pair.alt,
        &[
            "workspace",
            "add",
            "one",
            first.0.to_str().unwrap(),
            "topic",
        ],
    ));
    ok(git(
        &pair.git,
        &["worktree", "add", first.1.to_str().unwrap(), "topic"],
    ));
    // the branch of a tree made here, and the one of the repository's own
    for (branch, holder) in [
        ("topic", &first),
        ("main", &(pair.alt.clone(), pair.git.clone())),
    ] {
        let (ours, theirs) = (at("a", "two"), at("g", "two"));
        let by_alt = alt(
            &pair.alt,
            &["workspace", "add", "two", ours.to_str().unwrap(), branch],
        );
        let by_git = git(
            &pair.git,
            &["worktree", "add", theirs.to_str().unwrap(), branch],
        );
        let (a, g) = (refused(by_alt, &holder.0), refused(by_git, &holder.1));
        assert_eq!(a, g, "{branch}");
        assert_eq!(a.0, Some(128), "{branch}");
        let used = format!("fatal: '{branch}' is already used by worktree at '<tree>'\n");
        assert!(a.2.ends_with(&used), "{branch}: {}", a.2);
        assert!(!ours.exists(), "{branch}");
    }
}

#[test]
fn a_switch_to_a_branch_another_tree_has_is_refused_in_git_words() {
    let pair = Pair::new();
    pair.write("f", "1\n");
    pair.commit_all("base");
    pair.both(&["branch", "topic"]);
    let trees = crate::scene::Scene::new();
    let made = (trees.path().join("a"), trees.path().join("g"));
    ok(alt(
        &pair.alt,
        &["workspace", "add", "one", made.0.to_str().unwrap(), "topic"],
    ));
    ok(git(
        &pair.git,
        &["worktree", "add", made.1.to_str().unwrap(), "topic"],
    ));
    let own = (pair.alt.clone(), pair.git.clone());
    // from the repository's own tree onto the branch of the one made
    // here, and back the other way
    let cases: [(&(_, _), &(_, _), &[&str], i32); 10] = [
        (&own, &made, &["switch", "topic"], 128),
        (&own, &made, &["checkout", "topic"], 128),
        (&own, &made, &["switch", "-q", "topic"], 128),
        (&own, &made, &["checkout", "-q", "topic"], 128),
        (&own, &made, &["switch", "-C", "topic", "main"], 128),
        (&own, &made, &["checkout", "-B", "topic", "main"], 128),
        (&made, &own, &["switch", "main"], 128),
        (&made, &own, &["checkout", "main"], 128),
        // a branch to be made is refused for being there
        (&own, &made, &["checkout", "-b", "topic", "main"], 128),
        (&made, &made, &["switch", "topic"], 0),
    ];
    for (from, holder, args, code) in cases {
        let (a, g) = (alt(&from.0, args), git(&from.1, args));
        let (a, g) = (refused(a, &holder.0), refused(g, &holder.1));
        assert_eq!(a, g, "{args:?}");
        assert_eq!(a.0, Some(code), "{args:?}");
    }
    // nothing moved in either
    for (tree, head) in [(&own, "main"), (&made, "topic")] {
        let at = |o| ok(o).trim().to_owned();
        let ours = at(alt(&tree.0, &["branch", "--show-current"]));
        assert_eq!(ours, at(git(&tree.1, &["branch", "--show-current"])));
        assert_eq!(ours, head);
    }
}
