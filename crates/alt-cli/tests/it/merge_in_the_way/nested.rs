//! A repository of its own, nothing of which is tracked, standing where a
//! merge or a switch brings a path, beside git's: its directory does not
//! give way to a file, a file of its own stops the one that would be
//! written over it, and what its ignore file hides gives way. Whatever
//! is refused is refused before anything is changed.

use std::path::Path;

use super::scene;
use crate::like_git::{Pair, alt, fails, git, ok};

/// The repositories made, the files written beside them, and whether
/// the command goes on.
type Nested = (&'static [&'static str], &'static [&'static str], bool);

/// On the branches of [`scene`], where `side` brings the files `nf`, `d`
/// and `n/f`.
const NESTED: [Nested; 12] = [
    (&["nf"], &[], false),
    (&["nf"], &["nf/loose"], false),
    (&["nf"], &["nf/loose.ign"], false),
    (&["d/sub"], &[], false),
    (&["d/sub"], &["d/sub/loose"], false),
    (&["n"], &["n/f"], false),
    (&["n"], &["n/f/g"], false),
    (&["n"], &["n/other"], true),
    (&["n"], &[], true),
    (&["n"], &["n/.gitignore", "n/f"], true),
    // the control directory of an alt repository is a file to git
    (&[], &["nf/.alt/HEAD"], false),
    (&[], &["nf/.alt/HEAD", "nf/loose"], false),
];

fn stand(root: &Path, (repositories, files, _): Nested) {
    for repository in repositories {
        let at = root.join(repository);
        std::fs::create_dir_all(&at).unwrap();
        ok(git(&at, &["init", "-q", "."]));
    }
    for file in files {
        let at = root.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        let text = match file.ends_with(".gitignore") {
            true => "f\n",
            false => "loose\n",
        };
        std::fs::write(at, text).unwrap();
    }
}

/// Every file beneath `root` that a control directory of a repository
/// in it holds, with its content.
fn kept_by_repositories(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut stack: Vec<(std::path::PathBuf, bool)> = Vec::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let top = matches!(path.file_name().unwrap().to_str(), Some(".alt" | ".git"));
        if !top && path.symlink_metadata().unwrap().is_dir() {
            stack.push((path, false));
        }
    }
    while let Some((dir, inside)) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let control = matches!(path.file_name().unwrap().to_str(), Some(".alt" | ".git"));
            if path.symlink_metadata().unwrap().is_dir() {
                stack.push((path, inside || control));
            } else if inside {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned();
                found.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

/// Runs `args` on `branch` with `nested` in the way, in both: the same
/// status, the same words where it is refused, the same index, files and
/// branches after it, and nothing a repository keeps touched.
fn alike(branch: &str, nested: Nested, args: &[&str]) -> Option<i32> {
    let pair = scene();
    pair.both(&["switch", branch]);
    for root in [&pair.alt, &pair.git] {
        stand(root, nested);
    }
    let kept = kept_by_repositories(&pair.alt);
    let (a, g) = (alt(&pair.alt, args), git(&pair.git, args));
    let told = format!("{branch} {nested:?} {args:?}");
    assert_eq!(a.status.code(), g.status.code(), "{told}");
    let said = String::from_utf8_lossy(&a.stderr);
    let git_said = String::from_utf8_lossy(&g.stderr);
    if !g.status.success() {
        let said_as_git = said.starts_with(&*git_said);
        assert!(said_as_git, "{told}\nalt: {said}\ngit: {git_said}");
    }
    pair.assert_same_state();
    assert_eq!(kept_by_repositories(&pair.alt), kept, "{told}");
    // a write goes through after it: nothing is left to recover
    ok(alt(&pair.alt, &["branch", "after"]));
    a.status.code()
}

fn codes(went: i32, stopped: i32) -> [Option<i32>; 12] {
    NESTED.map(|(_, _, goes)| Some(if goes { went } else { stopped }))
}

#[test]
fn a_fast_forward_and_a_switch_meet_a_repository_as_in_git() {
    for args in [
        &["merge", "side"][..],
        &["switch", "side"],
        &["checkout", "side"],
    ] {
        let ended = NESTED.map(|nested| alike("behind", nested, args));
        assert_eq!(ended, codes(0, 1), "{args:?}");
    }
}

#[test]
fn a_merge_commit_meets_a_repository_as_in_git() {
    for (branch, args) in [
        ("main", &["merge", "side"][..]),
        ("behind", &["merge", "--no-ff", "side"]),
    ] {
        let ended = NESTED.map(|nested| alike(branch, nested, args));
        assert_eq!(ended, codes(0, 2), "{branch}");
    }
    let ended = NESTED.map(|nested| alike("clash", nested, &["merge", "side"]));
    assert_eq!(ended, codes(1, 2));
}

/// git removes a repository an ignore rule hides with the directory a
/// file takes the place of. alt keeps no record it could bring such a
/// repository back from, and stops as it does where no rule hides it.
#[test]
fn a_repository_an_ignore_rule_hides_stops_the_file_that_would_take_its_place() {
    for (branch, args, code) in [
        ("behind", &["switch", "side"][..], 1),
        ("behind", &["merge", "side"], 1),
        ("main", &["merge", "side"], 2),
    ] {
        let pair = scene();
        pair.both(&["switch", branch]);
        stand(&pair.alt, (&["x.ign"], &["x.ign/loose"], false));
        let kept = kept_by_repositories(&pair.alt);
        let before = crate::like_git::files(&pair.alt);
        let stopped = alt(&pair.alt, args);
        assert_eq!(stopped.status.code(), Some(code), "{args:?}");
        let said = String::from_utf8_lossy(&stopped.stderr);
        let lose = "error: Updating the following directories would lose untracked files in \
                    them:\n\tx.ign\n\nAborting\n";
        assert!(said.starts_with(lose), "{said}");
        assert_eq!(crate::like_git::files(&pair.alt), before);
        assert_eq!(kept_by_repositories(&pair.alt), kept);
        ok(alt(&pair.alt, &["branch", "after"]));
    }
}

/// A repository with a file of its own where `nf` comes, one with its own
/// `n/f`, and one with a directory there.
const STOPPING: [Nested; 3] = [NESTED[1], NESTED[5], NESTED[6]];

/// The same command in both, stopped by `nested` with `code`: in git's
/// words, and with nothing changed.
fn stopped(pair: &Pair, nested: Nested, args: &[&str], code: i32) {
    stopped_with(pair, nested, args, (code, code));
}

/// [`stopped`], where alt ends with the one status and git with the
/// other.
fn stopped_with(pair: &Pair, nested: Nested, args: &[&str], (ours, theirs): (i32, i32)) {
    for root in [&pair.alt, &pair.git] {
        stand(root, nested);
    }
    let kept = kept_by_repositories(&pair.alt);
    let before = crate::like_git::files(&pair.alt);
    let said = fails(alt(&pair.alt, args), ours);
    let git_said = fails(git(&pair.git, args), theirs);
    assert!(said.starts_with(&git_said), "alt: {said}\ngit: {git_said}");
    pair.assert_same_state();
    assert_eq!(
        crate::like_git::files(&pair.alt),
        before,
        "{nested:?} {args:?}"
    );
    assert_eq!(kept_by_repositories(&pair.alt), kept, "{nested:?} {args:?}");
    ok(alt(&pair.alt, &["branch", "after"]));
}

#[test]
fn a_pick_a_rebase_a_revert_and_a_stash_meet_a_repository_as_in_git() {
    for nested in STOPPING {
        for (args, code) in [
            (&["cherry-pick", "side"][..], 128),
            (&["rebase", "side"], 1),
        ] {
            let pair = scene();
            pair.both(&["switch", "main"]);
            stopped(&pair, nested, args, code);
        }
        // a revert brings back what the last commit took away
        let pair = scene();
        pair.both(&["switch", "side"]);
        pair.remove("nf");
        pair.remove("n/f");
        pair.commit_all_at("gone", 1_700_000_005);
        for root in [&pair.alt, &pair.git] {
            std::fs::remove_dir(root.join("n")).unwrap();
        }
        stopped(&pair, nested, &["revert", "--no-edit", "HEAD"], 128);
        // a stash, what was put away
        let pair = scene();
        pair.both(&["switch", "behind"]);
        pair.write("nf", "put away\n");
        pair.write("n/f", "put away\n");
        pair.both(&["add", "nf", "n/f"]);
        pair.both(&["stash"]);
        // git ends a stash that is stopped with 128 from 2.56 on, as
        // alt does, and with 1 before that
        let late = crate::like_git::git_version() >= (2, 56);
        let by_git = if late { 128 } else { 1 };
        stopped_with(&pair, nested, &["stash", "pop"], (128, by_git));
    }
}
