//! A workspace whose tree takes names otherwise than the directory it
//! keeps what is its own in: a command asks in the tree itself, in a
//! directory it makes there under a name drawn for the question, notes,
//! and removes. No name in a tree is kept from the one who works in it:
//! what is there under the name alt once asked in, or under one that
//! looks like a name it draws, is that one's, and stays.

mod unasked;

use std::path::{Path, PathBuf};

use crate::casefold::place;
use crate::casefold_wider::cut;
use crate::like_git::{alt, ok};

/// A store where case is told apart, with a workspace `ws` whose tree
/// is where case is folded. The branch `two` brings a name with a
/// letter beyond the plain ones, which is asked about.
fn apart() -> (
    alt_os::temp::TempDir,
    alt_os::temp::TempDir,
    PathBuf,
    PathBuf,
) {
    let (plain, folding) = (
        alt_os::temp::tempdir().unwrap(),
        alt_os::temp::tempdir_in(place()).unwrap(),
    );
    let repo = plain.path().join("r");
    std::fs::create_dir(&repo).unwrap();
    ok(alt(&repo, &["init", "."]));
    std::fs::write(repo.join("f"), "f\n").unwrap();
    ok(alt(&repo, &["add", "f"]));
    ok(alt(&repo, &["commit", "-m", "one"]));
    ok(alt(&repo, &["switch", "-c", "two"]));
    std::fs::write(repo.join("\u{e9}"), "p\n").unwrap();
    std::fs::write(repo.join("q"), "q\n").unwrap();
    ok(alt(&repo, &["add", "-A"]));
    ok(alt(&repo, &["commit", "-m", "two"]));
    ok(alt(&repo, &["switch", "main"]));
    ok(alt(&repo, &["branch", "side", "main"]));
    let tree = folding.path().join("tree");
    let add = ["workspace", "add", "ws", tree.to_str().unwrap(), "side"];
    ok(alt(&repo, &add));
    (plain, folding, repo, tree)
}

/// Every name in the tree at `root` with what the file there holds,
/// `/` for a directory; sorted.
fn all(root: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().display().to_string();
            match path.is_dir() {
                true => {
                    found.push((name, "/".to_owned()));
                    dirs.push(path);
                }
                false => found.push((name, std::fs::read_to_string(&path).unwrap())),
            }
        }
    }
    found.sort();
    found
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn what_is_in_a_tree_under_a_name_alt_asks_by_is_left_as_it_is() {
    let (_plain, _folding, repo, tree) = apart();
    // somebody's, under the name alt once asked in and one like those it draws
    for theirs in [
        ".alt-names-asked",
        ".alt-asked-0123456789abcdef",
        "d/.alt-names-asked",
    ] {
        std::fs::create_dir_all(tree.join(theirs)).unwrap();
        std::fs::write(tree.join(theirs).join("mine"), "mine\n").unwrap();
    }
    std::fs::write(tree.join(".alt-asked-fedcba9876543210"), "").unwrap();
    let before = all(&tree);
    let list = repo.join(".alt/points");
    let merged = cut(
        &tree,
        &["merge", "two"],
        &format!("list:{}", list.display()),
    );
    assert_eq!(merged.status.code(), Some(0), "{merged:?}");
    let points = std::fs::read_to_string(&list).unwrap();
    // it asked in the tree, and noted the place first
    assert!(points.contains("asked among:noted\n"), "{points}");
    let after = all_but(&tree, &["q", "\u{e9}"]);
    assert_eq!(after, before);
    assert!(!repo.join(".alt/workspaces/ws/names-asked.in").exists());
    // what is there under those names is seen, and staged as any path is
    let state = ok(alt(&tree, &["status"]));
    assert!(state.contains(".alt-names-asked/"), "{state}");
    ok(alt(&tree, &["add", "-A"]));
    let staged = ok(alt(&tree, &["status"]));
    for theirs in [
        ".alt-names-asked/mine",
        ".alt-asked-0123456789abcdef/mine",
        "d/.alt-names-asked/mine",
        ".alt-asked-fedcba9876543210",
    ] {
        let new = format!("new file:   {theirs}\n");
        assert!(staged.contains(&new), "{theirs}: {staged}");
    }
    ok(alt(&tree, &["commit", "-m", "mine"]));
    assert_eq!(after, all_but(&tree, &["q", "\u{e9}"]));
}

/// [`all`] of the tree at `root`, but for the names `left_out`.
fn all_but(root: &Path, left_out: &[&str]) -> Vec<(String, String)> {
    let mut found = all(root);
    found.retain(|(name, _)| !left_out.contains(&name.as_str()));
    found
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn what_a_command_cut_short_left_in_a_tree_goes_by_its_note_and_nothing_else_does() {
    let (_plain, _folding, repo, tree) = apart();
    let theirs = tree.join(".alt-asked-0123456789abcdef");
    std::fs::create_dir(&theirs).unwrap();
    std::fs::write(theirs.join("a"), "").unwrap();
    ok(alt(&tree, &["add", "-A"]));
    ok(alt(&tree, &["commit", "-m", "theirs"]));
    let before = all(&tree);
    let notes = repo.join(".alt/workspaces/ws/names-asked.in");
    let list = repo.join(".alt/points");
    let whole = cut(
        &tree,
        &["merge", "two"],
        &format!("list:{}", list.display()),
    );
    assert_eq!(whole.status.code(), Some(0), "{whole:?}");
    let points = std::fs::read_to_string(&list).unwrap();
    ok(alt(&tree, &["reset", "--hard", "HEAD~1"]));
    assert_eq!(all(&tree), before);
    for (point, made) in [("asked among:noted", false), ("names asked", true)] {
        let at = points.lines().position(|passed| passed == point);
        let at = at.unwrap_or_else(|| panic!("{point}: {points}")) + 1;
        let killed = cut(&tree, &["merge", "two"], &at.to_string());
        assert_eq!(killed.status.code(), None, "{point}");
        assert_eq!(std::fs::read_dir(&notes).unwrap().count(), 1, "{point}");
        assert_eq!(all(&tree) != before, made, "{point}");
        // what is left is no part of the tree to a command that only looks
        assert_eq!(ok(alt(&tree, &["status", "--porcelain"])), "", "{point}");
        // a command that writes clears it away before it looks at the tree
        ok(alt(&tree, &["add", "-A"]));
        assert!(!notes.exists(), "{point}");
        assert_eq!(all(&tree), before, "{point}");
        let state = ok(alt(&tree, &["status"]));
        assert!(
            !state.contains("Changes to be committed"),
            "{point}: {state}"
        );
    }
    ok(alt(&tree, &["merge", "two"]));
    assert_eq!(std::fs::read_to_string(tree.join("q")).unwrap(), "q\n");
    assert!(theirs.join("a").exists());
}

/// A note of a place that cannot be reached stops no command: it is
/// told of once, with the place, the note and what to do with it, and
/// stays for a command that can reach the place. A note of a place that
/// cannot be is done with, and a name that is now a link is left alone
/// with what it leads to.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_note_that_cannot_be_followed_is_told_of_once_and_stops_no_command() {
    let (_plain, _folding, repo, tree) = apart();
    let notes = repo.join(".alt/workspaces/ws/names-asked.in");
    std::fs::create_dir(&notes).unwrap();
    let note = |drawn: &str, at: &Path| {
        let place = at.join(format!(".alt-asked-{drawn}"));
        std::fs::write(notes.join(drawn), place.to_str().unwrap()).unwrap();
        place
    };
    // beneath a link to itself, at a name no file system takes, and
    // where a link to somebody's directory now is
    std::os::unix::fs::symlink("round", tree.join("round")).unwrap();
    let place = note("4123456789abcdef", &tree.join("round"));
    note("5123456789abcdef", &tree.join("n".repeat(300)));
    let (linked, theirs) = (note("6123456789abcdef", &tree), tree.join("theirs"));
    std::fs::create_dir(&theirs).unwrap();
    std::fs::write(theirs.join("empty"), "").unwrap();
    std::os::unix::fs::symlink(&theirs, &linked).unwrap();
    std::fs::write(notes.join("7-0123"), "nobody's").unwrap();
    for warned in [1, 0] {
        let added = alt(&tree, &["add", "theirs"]);
        let said = String::from_utf8_lossy(&added.stderr).into_owned();
        assert_eq!(added.status.code(), Some(0), "{said}");
        assert_eq!(said.matches("warning: ").count(), warned, "{said}");
        let kept = notes.join("4123456789abcdef");
        let named = [place.to_str().unwrap(), kept.to_str().unwrap()];
        assert!(
            warned == 0 || named.iter().all(|path| said.contains(path)),
            "{said}"
        );
        assert!(kept.exists() && !notes.join("5123456789abcdef").exists());
        assert!(!notes.join("6123456789abcdef").exists() && notes.join("7-0123").exists());
    }
    assert!(linked.symlink_metadata().unwrap().is_symlink() && theirs.join("empty").exists());
    assert!(ok(alt(&tree, &["status"])).contains("new file:   theirs/empty"));
    // done with once the place can be reached
    std::fs::remove_file(tree.join("round")).unwrap();
    ok(alt(&tree, &["add", "theirs"]));
    assert!(!notes.join("4123456789abcdef").exists());
}

/// A workspace cut short while its tree is asked how it takes names
/// leaves the directory it asked in where the tree was to be. Made
/// again, the workspace has nothing in its tree but what its branch has.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_workspace_cut_short_as_it_is_made_leaves_nothing_in_the_tree_it_is_made_in_again() {
    let (_plain, folding, repo, ws) = apart();
    let list = repo.join(".alt/points");
    let place = |name: &str| folding.path().join(name).display().to_string();
    for branch in ["third", "fourth"] {
        ok(alt(&repo, &["branch", branch, "main"]));
    }
    let whole = ["workspace", "add", "wa", &place("a"), "third"];
    let whole = cut(&repo, &whole, &format!("list:{}", list.display()));
    assert_eq!(whole.status.code(), Some(0), "{whole:?}");
    let points = std::fs::read_to_string(&list).unwrap();
    let at = points.lines().position(|passed| passed == "names asked");
    let at = at.unwrap_or_else(|| panic!("{points}")) + 1;
    let again = ["workspace", "add", "wb", &place("b"), "fourth"];
    let killed = cut(&repo, &again, &at.to_string());
    assert_eq!(killed.status.code(), None);
    let left = all(&folding.path().join("b"));
    assert!(
        left.iter().any(|(name, _)| name.starts_with(".alt-asked-")),
        "{left:?}"
    );
    // made again from another workspace, whose own lock clears nothing
    // of what the store keeps
    ok(alt(&ws, &again));
    let tree = folding.path().join("b");
    assert_eq!(
        all_but(&tree, &[".alt"]),
        [("f".to_owned(), "f\n".to_owned())]
    );
    assert_eq!(ok(alt(&tree, &["status", "--porcelain"])), "");
}
