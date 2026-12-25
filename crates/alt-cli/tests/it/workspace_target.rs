//! Where `alt workspace add` puts a tree, beside `git worktree add`: only
//! where nothing is, or in an empty directory; never over the repository,
//! a directory above it or another directory with something in it.

use crate::like_git::{alt, fails, git, ok, told};
use crate::twin::{history, placed};

mod foreign;

#[test]
fn a_tree_goes_only_where_nothing_is_as_git_puts_one() {
    let pair = history();
    let above = pair.alt.parent().unwrap();
    std::fs::create_dir(above.join("full")).unwrap();
    std::fs::write(above.join("full/kept"), "kept\n").unwrap();
    std::fs::write(above.join("file"), "file\n").unwrap();
    let (alt_root, git_root) = (pair.alt.to_str().unwrap(), pair.git.to_str().unwrap());
    // `main` is checked out already: where the tree goes is said first
    for branch in ["side", "main"] {
        for (at, git_at) in [
            ("../full", "../full"),
            ("../file", "../file"),
            ("..", ".."),
            (".", "."),
            (alt_root, git_root),
        ] {
            let said = fails(alt(&pair.alt, &["workspace", "add", "w", at, branch]), 128);
            let git_said = fails(git(&pair.git, &["worktree", "add", git_at, branch]), 128);
            assert_eq!(placed(&pair, told(&said)), placed(&pair, &git_said));
            let preparing = format!("Preparing worktree (checking out '{branch}')\n");
            let exists = format!("fatal: '{at}' already exists\n");
            assert_eq!(told(&said), format!("{preparing}{exists}"));
            assert!(!pair.alt.join(".alt/workspaces/w").exists(), "{at}");
        }
    }
    assert_eq!(
        std::fs::read_to_string(above.join("full/kept")).unwrap(),
        "kept\n"
    );
    assert_eq!(std::fs::read_dir(above.join("full")).unwrap().count(), 1);
    assert_eq!(
        std::fs::read_to_string(above.join("file")).unwrap(),
        "file\n"
    );
    let listed = ok(alt(&pair.alt, &["workspace", "list"]));
    assert_eq!(listed.lines().count(), 1, "{listed}");

    // an empty directory takes the tree, as it does for git
    std::fs::create_dir(above.join("empty")).unwrap();
    std::fs::create_dir(above.join("empty.git")).unwrap();
    ok(alt(
        &pair.alt,
        &["workspace", "add", "w", "../empty", "side"],
    ));
    let add = ["worktree", "add", "-q", "../empty.git", "side"];
    ok(git(&pair.git, &add));
    assert_eq!(
        std::fs::read_to_string(above.join("empty/s")).unwrap(),
        "s\n"
    );
    assert_eq!(
        std::fs::read_to_string(above.join("empty.git/s")).unwrap(),
        "s\n"
    );
}
