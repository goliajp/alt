//! How a branch stands beside its upstream, at the head of `alt status`
//! and of a commit with nothing to commit, beside git's: up to date,
//! ahead, behind, diverged and gone.

use std::path::Path;
use std::process::Output;

use crate::like_git::{Pair, git, ok};

/// alt in `at` with `args`, a commit on a flow branch allowed.
fn alt(at: &Path, args: &[&str]) -> Output {
    let mut alt = crate::alt_command();
    alt.current_dir(at)
        .env("ALT_NO_DAEMON", "1")
        .env("ALT_PROTECTED_OVERRIDE", "1")
        .args(args);
    alt.output().unwrap()
}

/// Runs `args` in the clone of each and asks that both end with `code`
/// and print the same; what they printed.
fn alike(clones: (&Path, &Path), args: &[&str], code: i32) -> String {
    let (a, g) = (alt(clones.0, args), git(clones.1, args));
    let text = |o: &Output| String::from_utf8_lossy(&o.stdout).into_owned();
    assert_eq!(
        a.status.code(),
        Some(code),
        "{args:?} {}",
        String::from_utf8_lossy(&a.stderr)
    );
    assert_eq!(
        g.status.code(),
        Some(code),
        "{args:?} {}",
        String::from_utf8_lossy(&g.stderr)
    );
    assert_eq!(text(&a), text(&g), "{args:?}");
    text(&g)
}

/// Commits a file `name` in each clone.
fn committed(clones: (&Path, &Path), name: &str) {
    for (at, run) in [
        (clones.0, alt as fn(&Path, &[&str]) -> Output),
        (clones.1, git),
    ] {
        std::fs::write(at.join(name), format!("{name}\n")).unwrap();
        ok(run(at, &["add", name]));
        ok(run(at, &["commit", "-q", "-m", name]));
    }
}

#[test]
fn a_branch_is_shown_beside_its_upstream_as_git_shows_it() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    let dir = pair.alt.parent().unwrap();
    ok(alt(dir, &["clone", "-q", "git", "a"]));
    ok(git(dir, &["clone", "-q", "git", "g"]));
    let (a, g) = (dir.join("a"), dir.join("g"));
    let clones = (a.as_path(), g.as_path());

    let said = alike(clones, &["commit", "-m", "nothing"], 1);
    let up_to_date = "On branch main\nYour branch is up to date with 'origin/main'.\n\n";
    assert_eq!(
        said,
        format!("{up_to_date}nothing to commit, working tree clean\n")
    );
    alike(clones, &["status"], 0);

    committed(clones, "ahead");
    let said = alike(clones, &["commit", "-m", "nothing"], 1);
    assert!(
        said.contains("Your branch is ahead of 'origin/main' by 1 commit.\n  (use \"git push\""),
        "{said}"
    );
    alike(clones, &["status"], 0);

    // the source moves on: the two have diverged once it is fetched
    std::fs::write(pair.git.join("b"), "b\n").unwrap();
    ok(git(&pair.git, &["add", "b"]));
    ok(git(&pair.git, &["commit", "-q", "-m", "b"]));
    ok(alt(clones.0, &["fetch", "-q"]));
    ok(git(clones.1, &["fetch", "-q"]));
    let said = alike(clones, &["status"], 0);
    assert!(
        said.contains("have diverged,\nand have 1 and 1 different commits each"),
        "{said}"
    );
    assert!(said.contains("if you want to integrate"), "{said}");
    let said = alike(clones, &["commit", "-m", "nothing"], 1);
    assert!(!said.contains("if you want to integrate"), "{said}");

    // behind, once what was committed here is taken back
    for (at, run) in [
        (clones.0, alt as fn(&Path, &[&str]) -> Output),
        (clones.1, git),
    ] {
        ok(run(at, &["reset", "-q", "--hard", "HEAD~1"]));
    }
    let said = alike(clones, &["status"], 0);
    assert!(
        said.contains("behind 'origin/main' by 1 commit, and can be fast-forwarded"),
        "{said}"
    );
    for (at, run) in [
        (clones.0, alt as fn(&Path, &[&str]) -> Output),
        (clones.1, git),
    ] {
        ok(run(at, &["config", "advice.statusHints", "false"]));
    }
    alike(clones, &["status"], 0);

    // gone, where the branch followed has no remote-tracking ref
    for (at, run) in [
        (clones.0, alt as fn(&Path, &[&str]) -> Output),
        (clones.1, git),
    ] {
        ok(run(at, &["config", "branch.main.merge", "refs/heads/nope"]));
    }
    let said = alike(clones, &["status"], 0);
    assert!(said.contains("but the upstream is gone.\n\n"), "{said}");
}

/// With `status.aheadBehind` off, a commit with nothing to commit, as a
/// status, tells only that the branch and its upstream are apart.
#[test]
fn a_branch_apart_from_its_upstream_is_told_as_git_tells_it_without_counting() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    let dir = pair.alt.parent().unwrap();
    ok(alt(dir, &["clone", "-q", "git", "a"]));
    ok(git(dir, &["clone", "-q", "git", "g"]));
    let (a, g) = (dir.join("a"), dir.join("g"));
    let clones = (a.as_path(), g.as_path());
    committed(clones, "ahead");
    ok(alt(clones.0, &["config", "status.aheadBehind", "false"]));
    ok(git(clones.1, &["config", "status.aheadBehind", "false"]));
    let said = alike(clones, &["commit", "-m", "nothing"], 1);
    let apart = "Your branch and 'origin/main' refer to different commits.\n  \
                 (use \"git status --ahead-behind\" for details)\n";
    assert!(said.contains(apart), "{said}");
    alike(clones, &["status"], 0);
}
