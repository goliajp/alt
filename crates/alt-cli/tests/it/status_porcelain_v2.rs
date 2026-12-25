//! `alt status --porcelain=v2` beside git's: the lines of the branch,
//! and each path with its modes and object ids in HEAD, the index and
//! the files.

use crate::like_git::{Pair, alt, git, ok};

fn base() -> Pair {
    let pair = Pair::new();
    for name in [
        "kept", "edited", "staged", "both", "gone", "removed", "moved",
    ] {
        pair.write(name, &format!("{name}\none\ntwo\nthree\nfour\n"));
    }
    pair.write("d/inner", "inner\n");
    pair.commit_all("base");
    pair
}

#[test]
fn every_state_has_the_line_git_gives_it() {
    let pair = base();
    assert_eq!(pair.same(&["status", "--porcelain=v2"]), "");
    pair.write("edited", "edited\nchanged\n");
    pair.write("staged", "staged\nchanged\n");
    pair.both(&["add", "staged"]);
    pair.write("both", "both\nstaged\n");
    pair.both(&["add", "both"]);
    pair.write("both", "both\nstaged\nand more\n");
    pair.remove("gone");
    pair.both(&["rm", "-q", "removed"]);
    pair.both(&["mv", "moved", "renamed"]);
    pair.write("new", "new\n");
    pair.both(&["add", "new"]);
    pair.write("new", "new\nedited\n");
    pair.write("untracked", "u\n");
    pair.write("fresh/a", "a\n");
    pair.write("d/loose", "l\n");
    #[cfg(unix)]
    for root in [&pair.alt, &pair.git] {
        use std::os::unix::fs::PermissionsExt;
        let run = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(root.join("kept"), run).unwrap();
    }
    let said = pair.same(&["status", "--porcelain=v2"]);
    assert!(said.contains("\n2 R. N... "), "{said}");
    assert_eq!(
        pair.same(&["status", "--porcelain=2", "-uno"])
            .lines()
            .count(),
        8
    );
    pair.same(&["status", "--porcelain=v2", "-uall"]);
    // from a directory the names are from there
    let inside = ok(alt(&pair.alt.join("d"), &["status", "--porcelain=v2"]));
    assert_eq!(
        inside,
        ok(git(&pair.git.join("d"), &["status", "--porcelain=v2"]))
    );
    assert!(inside.contains(" ../new\n"), "{inside}");
}

#[test]
fn paths_in_conflict_carry_each_stage() {
    let pair = Pair::new();
    for name in ["both", "ours-gone", "theirs-gone"] {
        pair.write(name, &format!("{name}\n"));
    }
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["switch", "-c", "side"]);
    pair.write("both", "side\n");
    pair.write("ours-gone", "side\n");
    pair.remove("theirs-gone");
    pair.write("added", "side\n");
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "main"]);
    pair.write("both", "main\n");
    pair.remove("ours-gone");
    pair.write("theirs-gone", "main\n");
    pair.write("added", "main\n");
    pair.commit_all_at("main", 1_700_000_003);
    pair.run(&["merge", "side"]);
    let said = pair.same(&["status", "--porcelain=v2", "--branch"]);
    assert_eq!(said.lines().filter(|l| l.starts_with("u ")).count(), 4);
}

#[test]
fn the_branch_lines_name_the_branch_and_its_upstream() {
    let pair = Pair::new();
    // yet to be born
    pair.same(&["status", "--porcelain=v2", "--branch"]);
    pair.write("a", "1\n");
    pair.commit_all_at("c1", 1_700_000_001);
    pair.write("a", "2\n");
    pair.commit_all_at("c2", 1_700_000_002);
    pair.same(&["status", "--porcelain=v2", "--branch"]);
    pair.both(&["branch", "--track", "up", "main"]);
    pair.both(&["switch", "-q", "up"]);
    pair.same(&["status", "--porcelain=v2", "--branch"]);
    pair.both(&["reset", "-q", "--hard", "HEAD~1"]);
    pair.same(&["status", "--porcelain=v2", "--branch"]);
    pair.write("a", "3\n");
    pair.commit_all_at("c3", 1_700_000_003);
    pair.same(&["status", "--porcelain=v2", "--branch"]);
    // an upstream that is gone is named, and nothing is counted
    pair.both(&["config", "branch.up.merge", "refs/heads/nosuch"]);
    pair.same(&["status", "--porcelain=v2", "--branch"]);
    pair.both(&["checkout", "-q", "HEAD~1"]);
    pair.same(&["status", "--porcelain=v2", "--branch"]);
}

#[test]
fn show_current_names_the_branch_or_nothing() {
    let pair = Pair::new();
    assert_eq!(pair.same(&["branch", "--show-current"]), "main\n");
    pair.write("a", "1\n");
    pair.commit_all("c1");
    pair.both(&["switch", "-q", "-c", "topic"]);
    assert_eq!(pair.same(&["branch", "--show-current"]), "topic\n");
    pair.both(&["checkout", "-q", "HEAD"]);
    pair.both(&["checkout", "-q", "--detach"]);
    assert_eq!(pair.same(&["branch", "--show-current"]), "");
}
