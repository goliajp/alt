//! What is kept of a step of a rebase that was refused, which tells
//! `--skip` the step to pass: it is kept until the rebase is gone back
//! into, and held against that rebase alone.

use std::path::{Path, PathBuf};

use crate::like_git::{alt, ok};

/// `topic` brings `n`, then `m`, and takes `m` away again; where it
/// `stops`, it then changes `f` otherwise than `main` does. `main` has
/// gone on. On `topic`, with a file nothing tracks at `m`.
fn refusing(stops: bool) -> (alt_os::temp::TempDir, PathBuf) {
    let held = alt_os::temp::tempdir().unwrap();
    let repo = held.path().join("r");
    std::fs::create_dir(&repo).unwrap();
    ok(alt(&repo, &["init", "."]));
    let commit = |file: &str, message: &str| {
        match std::fs::remove_file(repo.join(file)) {
            Ok(()) => {}
            Err(_) => std::fs::write(repo.join(file), format!("{file}\n")).unwrap(),
        }
        ok(alt(&repo, &["add", "-A"]));
        ok(alt(&repo, &["commit", "-m", message]));
    };
    let change = |content: &str, message: &str| {
        std::fs::write(repo.join("f"), content).unwrap();
        ok(alt(&repo, &["add", "f"]));
        ok(alt(&repo, &["commit", "-m", message]));
    };
    commit("f", "base");
    ok(alt(&repo, &["switch", "-c", "topic"]));
    for (file, message) in [("n", "brings n"), ("m", "brings m"), ("m", "takes m away")] {
        commit(file, message);
    }
    if stops {
        change("topic\n", "f of topic");
    }
    ok(alt(&repo, &["switch", "main"]));
    commit("g", "main goes on");
    if stops {
        change("main\n", "f of main");
    }
    ok(alt(&repo, &["switch", "topic"]));
    std::fs::write(repo.join("m"), "mine\n").unwrap();
    (held, repo)
}

fn mark(repo: &Path) -> PathBuf {
    repo.join(".alt/REBASE_REFUSED")
}

/// What `alt rebase` of `args` ends with and says, the rebase still
/// under way.
fn stops(repo: &Path, args: &[&str]) -> String {
    let out = alt(repo, &[&["rebase"], args].concat());
    let said = String::from_utf8_lossy(&[&out.stdout[..], &out.stderr].concat()).into_owned();
    assert_eq!(out.status.code(), Some(1), "{args:?}: {said}");
    assert!(repo.join(".alt/REBASE_STATE").exists(), "{args:?}: {said}");
    said
}

fn subjects(repo: &Path) -> String {
    ok(alt(repo, &["log", "--format=%s", "-n", "6"]))
}

/// A rebase that is not given up, the files of the commit it goes back
/// to having something in their way, has not forgotten the step it
/// refused: `--skip` passes that step still.
#[test]
fn a_rebase_that_could_not_be_given_up_still_passes_the_step_it_refused() {
    let (_held, repo) = refusing(false);
    stops(&repo, &["main"]);
    assert!(mark(&repo).exists());
    // a directory with a file of its own where `n` is to be again
    std::fs::remove_file(repo.join("n")).unwrap();
    std::fs::create_dir(repo.join("n")).unwrap();
    std::fs::write(repo.join("n/x"), "x\n").unwrap();
    let said = stops(&repo, &["--abort"]);
    assert!(said.contains("holding untracked files"), "{said}");
    std::fs::remove_dir_all(repo.join("n")).unwrap();
    std::fs::write(repo.join("n"), "n\n").unwrap();
    ok(alt(&repo, &["rebase", "--skip"]));
    let made = subjects(&repo);
    assert!(
        made.contains("brings n") && !made.contains("brings m"),
        "{made}"
    );
    assert_eq!(std::fs::read_to_string(repo.join("m")).unwrap(), "mine\n");
}

/// Passed over or made, the step that was refused is forgotten: the
/// rebase goes on to a step that stops, and nothing is kept of the one
/// before. What a rebase left that an older alt ended is gone as the
/// next begins.
#[test]
fn a_step_that_was_refused_is_forgotten_once_the_rebase_is_gone_back_into() {
    for leave in ["--skip", "--continue"] {
        let (_held, repo) = refusing(true);
        stops(&repo, &["main"]);
        assert!(mark(&repo).exists(), "{leave}");
        if leave == "--continue" {
            std::fs::remove_file(repo.join("m")).unwrap();
        }
        let said = stops(&repo, &[leave]);
        assert!(said.contains("CONFLICT"), "{leave}: {said}");
        assert!(!mark(&repo).exists(), "{leave}");
        ok(alt(&repo, &["rebase", "--abort"]));
    }
    let (_held, repo) = refusing(true);
    std::fs::remove_file(repo.join("m")).unwrap();
    std::fs::write(mark(&repo), "left\n").unwrap();
    let said = stops(&repo, &["main"]);
    assert!(said.contains("CONFLICT"), "{said}");
    assert!(!mark(&repo).exists());
}

/// What is kept of a refused step is held against the rebase it was
/// refused in: kept of one that began and ends elsewhere and stands on
/// the same commit, it tells `--skip` of no step to pass.
#[test]
fn a_step_refused_in_another_rebase_is_not_passed_over() {
    let (_held, repo) = refusing(false);
    stops(&repo, &["main"]);
    let kept = std::fs::read_to_string(mark(&repo)).unwrap();
    let (stands, step) = kept.split_once('\n').unwrap();
    let of: Vec<&str> = stands.split_whitespace().collect();
    assert_eq!(of.len(), 4, "{kept}");
    let other = format!("{} {} {} {}\n{step}", of[0], of[2], of[1], of[3]);
    std::fs::write(mark(&repo), other).unwrap();
    // the step is made again, refused again, and kept for this rebase
    let said = stops(&repo, &["--skip"]);
    assert!(said.contains("'m'"), "{said}");
    assert_eq!(std::fs::read_to_string(mark(&repo)).unwrap(), kept);
    ok(alt(&repo, &["rebase", "--skip"]));
    assert!(!subjects(&repo).contains("brings m"));
}

/// `topic` brings `m1`, then `m2`, and takes both away; `main` has gone
/// on. On `topic`, with a file nothing tracks at each: a rebase is
/// refused its first step, and its second once the first is passed.
fn refusing_twice() -> (alt_os::temp::TempDir, PathBuf) {
    let held = alt_os::temp::tempdir().unwrap();
    let repo = held.path().join("r");
    std::fs::create_dir(&repo).unwrap();
    ok(alt(&repo, &["init", "."]));
    let commit = |file: &str, message: &str| {
        std::fs::write(repo.join(file), format!("{file}\n")).unwrap();
        ok(alt(&repo, &["add", "-A"]));
        ok(alt(&repo, &["commit", "-m", message]));
    };
    commit("f", "base");
    ok(alt(&repo, &["switch", "-c", "topic"]));
    commit("m1", "brings m1");
    commit("m2", "brings m2");
    std::fs::remove_file(repo.join("m1")).unwrap();
    std::fs::remove_file(repo.join("m2")).unwrap();
    commit("r", "takes them away");
    ok(alt(&repo, &["switch", "main"]));
    commit("g", "main goes on");
    ok(alt(&repo, &["switch", "topic"]));
    for file in ["m1", "m2"] {
        std::fs::write(repo.join(file), "mine\n").unwrap();
    }
    let said = stops(&repo, &["--rebase-merges", "main"]);
    assert!(said.contains("'m1'"), "{said}");
    (held, repo)
}

/// A `--skip` cut short once the list without the refused step is
/// kept, and before what was kept of that step is forgotten: what is
/// kept names a step the list has no more, and the next `--skip` takes
/// no other step out for it. The list is that of a `--skip` which was
/// not cut short.
#[test]
fn what_is_kept_of_a_step_the_list_has_no_more_passes_no_other_step() {
    use crate::casefold_wider::cut;
    let list = |repo: &Path| {
        let state = std::fs::read_to_string(repo.join(".alt/REBASE_STATE")).unwrap();
        let steps = state.lines().filter(|line| line.starts_with("todo "));
        steps.collect::<Vec<_>>().join("\n")
    };
    let (held, whole) = refusing_twice();
    let points = held.path().join("points");
    let listing = format!("list:{}", points.display());
    let skipped = cut(&whole, &["rebase", "--skip"], &listing);
    assert_eq!(skipped.status.code(), Some(1), "{skipped:?}");
    let points = std::fs::read_to_string(&points).unwrap();
    let kept = points.lines().position(|point| point == "step-mark:after");
    let kept = kept.unwrap_or_else(|| panic!("{points}")) + 1;
    let (_held, repo) = refusing_twice();
    let killed = cut(&repo, &["rebase", "--skip"], &kept.to_string());
    assert_eq!(killed.status.code(), None, "{killed:?}");
    assert!(mark(&repo).exists());
    // the second step is come to, and refused as the first was
    let said = stops(&repo, &["--skip"]);
    assert!(said.contains("'m2'"), "{said}");
    assert_eq!(list(&repo), list(&whole));
    assert!(
        list(&repo).contains("todo reset onto\ntodo pick"),
        "{}",
        list(&repo)
    );
}
