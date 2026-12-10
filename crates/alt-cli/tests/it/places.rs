//! Where `alt rev-parse` says the repository and its trees are, beside
//! what git says in a repository with a second working tree.

use std::os::unix::fs::PermissionsExt;

use crate::like_git::{alt, fails, git, ok};
use crate::twin::{history, placed, second_tree};

#[test]
fn the_directories_are_named_as_git_names_them() {
    let pair = history();
    let (alt_tree, git_tree) = second_tree(&pair);
    for root in [&alt_tree, &git_tree] {
        std::fs::create_dir_all(root.join("d")).unwrap();
    }
    let options: [&[&str]; 14] = [
        &["--git-dir"],
        &["--git-common-dir"],
        &["--absolute-git-dir"],
        &["--show-toplevel"],
        &["--show-prefix"],
        &["--is-inside-work-tree"],
        &["--path-format=absolute", "--git-dir"],
        &["--path-format=absolute", "--git-common-dir"],
        &["--path-format=absolute", "--show-toplevel"],
        &["--path-format=relative", "--git-dir"],
        &["--path-format=relative", "--git-common-dir"],
        &["--path-format=relative", "--show-toplevel"],
        &["--show-toplevel", "--git-dir", "--git-common-dir"],
        &[
            "--path-format=absolute",
            "--git-common-dir",
            "--abbrev-ref",
            "HEAD",
        ],
    ];
    let places = [
        (pair.alt.clone(), pair.git.clone()),
        (pair.alt.join("d"), pair.git.join("d")),
        (alt_tree.clone(), git_tree.clone()),
        (alt_tree.join("d"), git_tree.join("d")),
    ];
    for (alt_dir, git_dir) in &places {
        for option in options {
            let args = [&["rev-parse"], option].concat();
            let said = placed(&pair, &ok(alt(alt_dir, &args)));
            let git_said = placed(&pair, &ok(git(git_dir, &args)));
            assert_eq!(said, git_said, "{args:?} in {}", alt_dir.display());
        }
    }
}

#[test]
fn a_workspace_has_a_directory_of_its_own_and_shares_the_repository() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let kept = pair.alt.join(".alt");
    let said = |dir: &std::path::Path, args: &[&str]| ok(alt(dir, args));
    let line = |path: &std::path::Path| format!("{}\n", path.display());
    assert_eq!(said(&tree, &["rev-parse", "--show-toplevel"]), line(&tree));
    assert_eq!(said(&tree, &["rev-parse", "--git-common-dir"]), line(&kept));
    assert_eq!(
        said(&tree, &["rev-parse", "--git-dir"]),
        line(&kept.join("workspaces/wt"))
    );
    let both = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    assert_eq!(said(&tree, &both), line(&kept));
    assert_eq!(said(&pair.alt, &both), line(&kept));
    assert_eq!(said(&pair.alt.join("d"), &both), line(&kept));
    assert_eq!(
        said(&pair.alt, &["rev-parse", "--git-dir", "--git-common-dir"]),
        ".alt\n.alt\n"
    );
    assert_eq!(
        said(&pair.alt.join("d"), &["rev-parse", "--git-common-dir"]),
        "../.alt\n"
    );
    // each tree is on its own branch
    assert_eq!(
        said(&tree, &["symbolic-ref", "--short", "-q", "HEAD"]),
        "side\n"
    );
    assert_eq!(
        said(&pair.alt, &["symbolic-ref", "--short", "-q", "HEAD"]),
        "main\n"
    );
    let from = [
        "-C",
        tree.to_str().unwrap(),
        "symbolic-ref",
        "--short",
        "-q",
        "HEAD",
    ];
    assert_eq!(said(&pair.alt, &from), "side\n");
}

#[test]
fn outside_a_repository_there_is_none() {
    let pair = history();
    let outside = pair.alt.parent().unwrap();
    let said = fails(alt(outside, &["rev-parse", "--is-inside-work-tree"]), 128);
    assert!(said.starts_with("fatal: not a"), "{said}");
    fails(git(outside, &["rev-parse", "--is-inside-work-tree"]), 128);
}

#[test]
fn an_object_is_there_or_is_not_by_the_status() {
    let pair = history();
    let there = |spec: &str, code: i32| {
        let (a, g) = pair.run(&["cat-file", "-e", spec]);
        assert_eq!(
            (a.status.code(), g.status.code()),
            (Some(code), Some(code)),
            "{spec}"
        );
        assert!(a.stdout.is_empty() && g.stdout.is_empty());
        if code == 1 {
            assert!(
                a.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&a.stderr)
            );
        }
    };
    let head = pair.same(&["rev-parse", "HEAD"]);
    for spec in [
        "HEAD",
        "HEAD^{commit}",
        "HEAD^{tree}",
        "HEAD:a",
        "v1",
        "ann",
        "ann^{commit}",
        head.trim(),
    ] {
        there(spec, 0);
    }
    there(&format!("{}^{{commit}}", head.trim()), 0);
    there(&format!("{}^{{commit}}", &head[..9]), 0);
    there("1234567890123456789012345678901234567890", 1);
    let missing = "1234567890123456789012345678901234567890^{commit}";
    let said = pair.same_failure(&["cat-file", "-e", missing], 128);
    assert_eq!(said, format!("fatal: Not a valid object name {missing}\n"));
    pair.same_failure(&["cat-file", "-e", "nosuch"], 128);
    pair.same_failure(&["cat-file", "-e", "HEAD:a^{commit}"], 128);
}

#[test]
fn an_object_that_cannot_be_read_is_not_said_to_have_no_name() {
    let pair = history();
    let head = pair.same(&["rev-parse", "HEAD"]);
    let (fan, rest) = head.trim().split_at(2);
    // alt reads a git repository as well: the commit HEAD names is a
    // file there, which is written over
    let object = pair.git.join(".git/objects").join(fan).join(rest);
    std::fs::set_permissions(&object, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::write(&object, b"not an object").unwrap();
    for spec in ["HEAD^{tree}", "HEAD:a"] {
        let unread = alt(&pair.git, &["cat-file", "-e", spec]);
        assert!(!unread.status.success(), "{spec}");
        let said = String::from_utf8_lossy(&unread.stderr);
        assert!(!said.contains("Not a valid object name"), "{said}");
        assert!(!said.contains("does not exist in"), "{said}");
        assert!(!said.trim().is_empty(), "{spec}");
        assert!(!git(&pair.git, &["cat-file", "-e", spec]).status.success());
    }
    // the name of what is not there is still told from that
    pair.same_failure(&["cat-file", "-e", "nosuch^{tree}"], 128);
}

#[test]
fn a_revision_that_names_nothing_is_printed_before_the_failure() {
    let pair = history();
    let (a, g) = pair.run(&["rev-parse", "HEAD", "abcdef1^{commit}"]);
    assert_eq!((a.status.code(), &a.stdout), (g.status.code(), &g.stdout));
    assert_eq!(a.status.code(), Some(128));
    assert!(String::from_utf8_lossy(&a.stdout).ends_with("abcdef1^{commit}\n"));
    let (a, g) = pair.run(&["rev-parse", "--verify", "--quiet", "abcdef1^{tree}"]);
    assert_eq!(
        (a.status.code(), a.stdout, a.stderr),
        (Some(1), Vec::new(), Vec::new())
    );
    assert_eq!(
        (g.status.code(), g.stdout, g.stderr),
        (Some(1), Vec::new(), Vec::new())
    );
}

#[test]
fn the_trees_are_listed_as_git_lists_its_working_trees() {
    let pair = history();
    // git's lines and the same order, with alt's `name` line beside them,
    // a line a reader of git's listing passes over
    let unnamed = |said: &str| {
        let lines = said.split_inclusive('\n');
        lines
            .filter(|line| !line.starts_with("name "))
            .collect::<String>()
    };
    let listed = |pair: &crate::like_git::Pair| {
        let said = ok(alt(&pair.alt, &["workspace", "list", "--porcelain"]));
        let git_said = ok(git(&pair.git, &["worktree", "list", "--porcelain"]));
        assert_eq!(placed(pair, &unnamed(&said)), placed(pair, &git_said));
        said
    };
    let alone = listed(&pair);
    let head = pair.same(&["rev-parse", "HEAD"]);
    let root = pair.alt.display();
    assert_eq!(
        alone,
        format!("worktree {root}\nname default\nHEAD {head}branch refs/heads/main\n\n")
    );
    let (tree, git_tree) = second_tree(&pair);
    let both = listed(&pair);
    // the repository's own tree first, then the workspace on its branch
    let side = pair.same(&["rev-parse", "side"]);
    let second = format!(
        "worktree {}\nname wt\nHEAD {side}branch refs/heads/side\n\n",
        tree.display()
    );
    assert_eq!(both, format!("{alone}{second}"));
    // the same from inside the second tree
    let inside = ok(alt(&tree, &["workspace", "list", "--porcelain"]));
    assert_eq!(inside, both);
    let git_inside = ok(git(&git_tree, &["worktree", "list", "--porcelain"]));
    assert_eq!(placed(&pair, &unnamed(&inside)), placed(&pair, &git_inside));
    let from = [
        "-C",
        tree.to_str().unwrap(),
        "workspace",
        "list",
        "--porcelain",
    ];
    assert_eq!(ok(alt(&pair.alt, &from)), both);
}

#[test]
fn the_json_listing_has_the_branch_and_the_commit_of_each_tree() {
    let pair = history();
    let (tree, _) = second_tree(&pair);
    let said = ok(alt(&pair.alt, &["workspace", "list", "--json"]));
    let (head, side) = (
        pair.same(&["rev-parse", "HEAD"]),
        pair.same(&["rev-parse", "side"]),
    );
    let expected = format!(
        "{{\"schema_version\":1,\"workspaces\":[\
         {{\"name\":\"default\",\"path\":\"{}\",\"current\":true,\"branch\":\"main\",\"head\":\"{}\"}},\
         {{\"name\":\"wt\",\"path\":\"{}\",\"current\":false,\"branch\":\"side\",\"head\":\"{}\"}}]}}\n",
        pair.alt.display(),
        head.trim(),
        tree.display(),
        side.trim()
    );
    assert_eq!(said, expected);
}
