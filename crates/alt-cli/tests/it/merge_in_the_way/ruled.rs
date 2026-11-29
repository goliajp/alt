//! Which of the files nothing tracks an ignore rule hides, by every place
//! a rule can come from, beside git's: a file a rule hides gives way to
//! the path a merge or a switch brings, and any other stops it.

use std::path::Path;

use crate::like_git::{Pair, alt, git, ok};

/// Where a rule is written.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// an ignore file of the working tree
    Tree(&'static str),
    /// the ignore file of the repository
    Repository,
    /// the ignore file of the user, named by `core.excludesFile`
    User,
}

/// The rules written, the files nothing tracks put in the way, and
/// whether the command goes on.
type Case = (
    &'static [(Place, &'static str)],
    &'static [&'static str],
    bool,
);

/// `side` brings `a.log`, `keep.log`, `build`, `out/b.o`, `sub/a.log`,
/// `sub/deep/c.tmp`, and changes the tracked `top.log`.
const CASES: [Case; 22] = [
    (&[], &["a.log"], false),
    (&[(Place::Tree(".gitignore"), "*.log\n")], &["a.log"], true),
    (
        &[(Place::Tree(".gitignore"), "*.log\n")],
        &["sub/a.log"],
        true,
    ),
    (
        &[(Place::Tree("sub/.gitignore"), "*.log\n")],
        &["sub/a.log"],
        true,
    ),
    (
        &[(Place::Tree("sub/.gitignore"), "*.log\n")],
        &["a.log"],
        false,
    ),
    (
        &[(Place::Repository, "*.log\n")],
        &["a.log", "sub/a.log"],
        true,
    ),
    (&[(Place::User, "*.log\n")], &["a.log", "sub/a.log"], true),
    // a rule that takes back what one before it hides
    (
        &[(Place::Tree(".gitignore"), "*.log\n!keep.log\n")],
        &["keep.log"],
        false,
    ),
    (
        &[(Place::Tree(".gitignore"), "*.log\n!keep.log\n")],
        &["a.log"],
        true,
    ),
    (
        &[(Place::Tree(".gitignore"), "!a.log\n*.log\n")],
        &["a.log"],
        true,
    ),
    // the file of a directory further in yields to none above it
    (
        &[
            (Place::Tree(".gitignore"), "*.log\n"),
            (Place::Tree("sub/.gitignore"), "!a.log\n"),
        ],
        &["sub/a.log"],
        false,
    ),
    // nor that of the working tree to the repository's, nor that to the user's
    (
        &[
            (Place::Repository, "*.log\n"),
            (Place::Tree(".gitignore"), "!a.log\n"),
        ],
        &["a.log"],
        false,
    ),
    (
        &[(Place::User, "*.log\n"), (Place::Repository, "!a.log\n")],
        &["a.log"],
        false,
    ),
    (
        &[(Place::Repository, "!a.log\n"), (Place::User, "*.log\n")],
        &["a.log"],
        false,
    ),
    // a rule for directories hides no file of that name
    (
        &[(Place::Tree(".gitignore"), "build/\n")],
        &["build"],
        false,
    ),
    (&[(Place::Tree(".gitignore"), "out/\n")], &["out/b.o"], true),
    (
        &[(Place::Tree(".gitignore"), "out/\n!out/b.o\n")],
        &["out/b.o"],
        true,
    ),
    // a rule with a slash holds from the directory of its file
    (
        &[(Place::Tree(".gitignore"), "/a.log\n")],
        &["sub/a.log"],
        false,
    ),
    (
        &[(Place::Tree(".gitignore"), "sub/deep/\n")],
        &["sub/deep/c.tmp"],
        true,
    ),
    (
        &[(Place::Tree("sub/.gitignore"), "/deep/*.tmp\n")],
        &["sub/deep/c.tmp"],
        true,
    ),
    (
        &[(Place::Tree(".gitignore"), "**/c.tmp\n")],
        &["sub/deep/c.tmp"],
        true,
    ),
    // a file where a directory is needed
    (&[(Place::Tree(".gitignore"), "sub\n")], &["sub"], true),
];

/// `main` and `behind` have `keep` and a tracked `top.log` that a rule
/// for `*.log` would hide; `side` adds the paths the cases stand in the way of
/// and changes `top`; `main` has one more commit.
fn scene() -> Pair {
    let pair = Pair::new();
    pair.write("keep", "keep\n");
    pair.write("top.log", "top\n");
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["branch", "behind"]);
    pair.both(&["switch", "-c", "side"]);
    for name in [
        "a.log",
        "keep.log",
        "build",
        "out/b.o",
        "sub/a.log",
        "sub/deep/c.tmp",
    ] {
        pair.write(name, &format!("{name} of side\n"));
    }
    pair.write("top.log", "top of side\n");
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "main"]);
    pair.write("c", "c\n");
    pair.commit_all_at("main", 1_700_000_003);
    pair
}

fn write(root: &Path, file: &str, text: &str) {
    let at = root.join(file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

fn rule(pair: &Pair, place: Place, text: &str) {
    match place {
        Place::Tree(file) => pair.write(file, text),
        Place::Repository => {
            write(&pair.alt, ".alt/git-import/info/exclude", text);
            write(&pair.git, ".git/info/exclude", text);
        }
        Place::User => {
            let file = pair.alt.parent().unwrap().join("ignored-by-the-user");
            std::fs::write(&file, text).unwrap();
            pair.both(&["config", "core.excludesFile", file.to_str().unwrap()]);
        }
    }
}

/// Runs `args` on `branch` with the files of `case` in the way under its
/// rules, in both: the same status, the same words where it is refused,
/// and the same index, files and branches after it.
fn alike(branch: &str, (rules, files, _): Case, args: &[&str]) -> Option<i32> {
    let pair = scene();
    pair.both(&["switch", branch]);
    for (place, text) in rules {
        rule(&pair, *place, text);
    }
    for file in files {
        pair.write(file, "loose\n");
    }
    let (a, g) = (alt(&pair.alt, args), git(&pair.git, args));
    let told = format!("{branch} {rules:?} {files:?} {args:?}");
    assert_eq!(a.status.code(), g.status.code(), "{told}");
    let said = String::from_utf8_lossy(&a.stderr);
    let git_said = String::from_utf8_lossy(&g.stderr);
    if !g.status.success() {
        let said_as_git = said.starts_with(&*git_said);
        assert!(said_as_git, "{told}\nalt: {said}\ngit: {git_said}");
    }
    pair.assert_same_state();
    a.status.code()
}

fn codes(went: i32, stopped: i32) -> [Option<i32>; 22] {
    CASES.map(|(_, _, goes)| Some(if goes { went } else { stopped }))
}

#[test]
fn a_rule_of_any_place_decides_what_gives_way_as_in_git() {
    for args in [&["switch", "side"][..], &["merge", "side"]] {
        let ended = CASES.map(|case| alike("behind", case, args));
        assert_eq!(ended, codes(0, 1), "{args:?}");
    }
    let ended = CASES.map(|case| alike("main", case, &["merge", "side"]));
    assert_eq!(ended, codes(0, 2));
}

/// A tracked file a rule would hide is a tracked file: changed, it stops
/// the command that would write over it.
#[test]
fn a_rule_hides_no_tracked_file() {
    for (branch, args, code) in [
        ("behind", &["switch", "side"][..], 1),
        ("behind", &["merge", "side"], 1),
        ("main", &["merge", "side"], 2),
    ] {
        let pair = scene();
        pair.both(&["switch", branch]);
        rule(&pair, Place::Tree(".gitignore"), "*.log\n");
        pair.write("top.log", "changed here\n");
        let said = pair.same_failure(args, code);
        assert!(
            said.contains("Your local changes to the following files"),
            "{said}"
        );
        assert!(said.contains("\ttop.log\n"), "{said}");
        pair.assert_same_state();
        // unchanged, it is written over as any tracked file is
        ok(alt(&pair.alt, &["checkout", "top.log"]));
        ok(git(&pair.git, &["checkout", "top.log"]));
        assert_eq!(alt(&pair.alt, args).status.code(), Some(0), "{args:?}");
        assert_eq!(git(&pair.git, args).status.code(), Some(0), "{args:?}");
        pair.assert_same_state();
    }
}
