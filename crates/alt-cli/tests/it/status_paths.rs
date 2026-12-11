//! `alt status <path>…` beside git's: the long view, `--porcelain` and
//! `-s` cut down to the paths given, from the root and from below it.

use crate::cwd_paths::listed;
use crate::like_git::{Pair, alt, fails, ok};

/// The same status in both: in the long view the lines git has besides its
/// advice and blank lines, as alt gives none of them; in the others all.
fn same_status(pair: &Pair, args: &[&str]) {
    let long = !args
        .iter()
        .any(|arg| ["--porcelain", "-s", "--short"].contains(arg));
    if !long {
        pair.same(args);
        return;
    }
    let (said, git_said) = pair.run(args);
    assert_eq!(said.status.code(), git_said.status.code(), "{args:?}");
    let text = |o: &std::process::Output| String::from_utf8_lossy(&o.stdout).into_owned();
    assert_eq!(listed(&text(&said)), listed(&text(&git_said)), "{args:?}");
}

/// A tree with a change of each kind, a rename, and untracked files in
/// directories with nothing tracked in them.
fn tree() -> Pair {
    let pair = Pair::new();
    for (path, content) in [("a", "a\n"), ("d/b", "b\n"), ("e/c", "c\n"), ("r", "r\n")] {
        pair.write(path, content);
    }
    pair.commit_all("first");
    pair.write("a", "a\nx\n");
    pair.write("d/b", "b\ny\n");
    pair.both(&["add", "d/b"]);
    pair.write("un/deep/z", "z\n");
    pair.write("un/deep/w", "w\n");
    pair.write("un/top", "t\n");
    pair.write("d/n", "n\n");
    pair.write("sp ace", "s\n");
    pair.both(&["mv", "r", "d/r2"]);
    pair
}

#[test]
fn the_status_of_the_paths_given_is_the_one_git_gives() {
    let pair = tree();
    let given: &[&[&str]] = &[
        &["d"],
        &["--", "d"],
        &["un/deep/z"],
        &["un/deep"],
        &["un"],
        &["un/deep/z", "un/top"],
        &["a"],
        &["r"],
        &["d/r2"],
        &["r", "d/r2"],
        &["nothing"],
        &["*.b"],
        &["d/*"],
        &["u*"],
        &["sp ace"],
        &["."],
        &["-uall", "un"],
        &["-uno", "d"],
    ];
    for paths in given {
        for view in [&[][..], &["--porcelain"], &["-s"], &["--short"]] {
            same_status(&pair, &[&["status"], view, paths].concat());
        }
    }
    let from_d: &[&[&str]] = &[&[], &["."], &[".."], &["../un/deep"], &["n", "../a"]];
    for paths in from_d {
        for view in [&[][..], &["--porcelain"], &["-s"]] {
            same_status(&pair, &[&["-C", "d", "status"], view, paths].concat());
        }
    }
    pair.both(&["config", "status.relativePaths", "false"]);
    pair.same(&["-C", "d", "status", "-s", ".."]);
    same_status(&pair, &["-C", "d", "status", ".."]);
}

#[test]
fn a_view_in_short_and_the_json_view_hold_only_the_paths_given() {
    let pair = tree();
    let json = ok(alt(&pair.alt, &["status", "--json", "d"]));
    assert!(json.contains("\"path\":\"d/b\""), "{json}");
    assert!(json.contains("\"untracked\":[\"d/n\"]"), "{json}");
    assert!(!json.contains("\"a\"") && !json.contains("un/"), "{json}");
    assert_eq!(pair.same(&["status", "-s", "nothing"]), "");
    fails(alt(&pair.alt, &["status", "-s", "--json"]), 129);
}
