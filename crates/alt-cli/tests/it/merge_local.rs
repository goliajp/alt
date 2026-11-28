//! `alt merge` with changes that are not committed, beside git's: a merge
//! goes on where it writes none of the changed files and is refused,
//! with the paths named, where it would write one.

use crate::like_git::{Pair, alt, git};

/// `base` with `a`, `b` and `c`; `side` changes `a` and adds `new`,
/// `main` changes `c`, `clash` is `main` with another `a`, and `behind`
/// is at `base`.
fn scene() -> Pair {
    let pair = Pair::new();
    for name in ["a", "b", "c"] {
        pair.write(name, &format!("{name}\n"));
    }
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["branch", "behind"]);
    pair.both(&["switch", "-c", "side"]);
    pair.write("a", "a side\n");
    pair.write("new", "n\n");
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "main"]);
    pair.write("c", "c main\n");
    pair.commit_all_at("main", 1_700_000_003);
    pair.both(&["switch", "-c", "clash"]);
    pair.write("a", "a clash\n");
    pair.commit_all_at("clash", 1_700_000_004);
    pair
}

/// What is left uncommitted before a merge.
#[derive(Clone, Copy, Debug)]
enum Left {
    Changed(&'static str),
    Staged(&'static str),
    Removed(&'static str),
    Untracked(&'static str),
    ChangedAndUntracked(&'static str, &'static str),
}

impl Left {
    fn leave(self, pair: &Pair) {
        match self {
            Left::Changed(path) => pair.write(path, "local\n"),
            Left::Staged(path) => {
                pair.write(path, "local\n");
                pair.both(&["add", path]);
            }
            Left::Removed(path) => pair.remove(path),
            Left::Untracked(path) => pair.write(path, "loose\n"),
            Left::ChangedAndUntracked(changed, loose) => {
                pair.write(changed, "local\n");
                pair.write(loose, "loose\n");
            }
        }
    }
}

const LEFT: [Left; 9] = [
    Left::Changed("b"),
    Left::Changed("a"),
    Left::Staged("b"),
    Left::Staged("a"),
    Left::Removed("b"),
    Left::Removed("a"),
    Left::Untracked("other"),
    Left::Untracked("new"),
    Left::ChangedAndUntracked("a", "new"),
];

/// Merges `side` into `branch` with `left` uncommitted, in both: the
/// same status, the same words where the merge is refused, and the same
/// index, files and branches after it.
fn merged_alike(branch: &str, left: Left, options: &[&str]) -> Option<i32> {
    let pair = scene();
    pair.both(&["switch", branch]);
    left.leave(&pair);
    let args = [&["merge"], options, &["side"]].concat();
    let (a, g) = (alt(&pair.alt, &args), git(&pair.git, &args));
    let told = format!("{branch} {left:?} {options:?}");
    assert_eq!(a.status.code(), g.status.code(), "{told}");
    let (said, git_said) = (
        String::from_utf8_lossy(&a.stderr),
        String::from_utf8_lossy(&g.stderr),
    );
    assert!(
        said.starts_with(&*git_said),
        "{told}\nalt: {said}\ngit: {git_said}"
    );
    pair.assert_same_state();
    pair.same(&["status", "--porcelain"]);
    a.status.code()
}

#[test]
fn a_fast_forward_goes_on_beside_what_it_does_not_write() {
    let codes: Vec<Option<i32>> = LEFT
        .iter()
        .map(|left| merged_alike("behind", *left, &[]))
        .collect();
    let (went, refused) = (Some(0), Some(1));
    assert_eq!(
        codes,
        [
            went, refused, went, refused, went, went, went, refused, refused
        ]
    );
}

#[test]
fn a_merge_commit_is_made_beside_what_it_does_not_write() {
    for (branch, options) in [("main", &[][..]), ("behind", &["--no-ff"])] {
        let codes: Vec<Option<i32>> = LEFT
            .iter()
            .map(|left| merged_alike(branch, *left, options))
            .collect();
        let (went, refused) = (Some(0), Some(2));
        assert_eq!(
            codes,
            [
                went, refused, refused, refused, went, went, went, refused, refused
            ],
            "{branch}"
        );
    }
}

#[test]
fn a_merge_stops_in_conflict_beside_what_it_does_not_write() {
    let codes: Vec<Option<i32>> = LEFT
        .iter()
        .map(|left| merged_alike("clash", *left, &[]))
        .collect();
    let (stopped, refused) = (Some(1), Some(2));
    assert_eq!(
        codes,
        [
            stopped, refused, refused, refused, stopped, stopped, stopped, refused, refused
        ]
    );
}

#[test]
fn a_merge_given_up_leaves_what_it_did_not_write() {
    let pair = scene();
    pair.write("b", "local\n");
    let (a, g) = pair.run(&["merge", "side"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    // nothing is merged while the one before waits
    for again in [&["merge", "side"], &["merge", "behind"]] {
        let (a, g) = pair.run(again);
        assert_eq!((a.status.code(), g.status.code()), (Some(128), Some(128)));
        let first = |o: &std::process::Output| {
            let said = String::from_utf8_lossy(&o.stderr);
            said.lines().next().unwrap_or_default().to_owned()
        };
        assert_eq!(first(&a), first(&g));
    }
    let (a, g) = pair.run(&["merge", "--abort"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    pair.assert_same_state();
    assert_eq!(pair.same(&["status", "--porcelain"]), " M b\n");
    assert_eq!(std::fs::read(pair.alt.join("b")).unwrap(), b"local\n");
}
