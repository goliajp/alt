//! What HEAD's log tells of a rebase that stopped on a conflict, beside
//! git's: the commit `--continue` makes, one the user makes in its
//! place, and the way back of `--abort`.

use crate::like_git::{Pair, SIGNING, alt, git, ok};

/// `side` off c1 with s1, which changes what c2 on `main` changes, and
/// a rebase of `side` onto `main` stopped on that, in both.
fn stopped() -> Pair {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    pair.both(&["branch", "side"]);
    pair.write("a", "2\n");
    pair.commit_all("c2");
    pair.both(&["switch", "side"]);
    pair.write("a", "s\n");
    pair.commit_all("s1");
    // git logs the name the rebase was given, which alt keeps no record
    // of: the commit itself reads the same in both
    let onto = ok(git(&pair.git, &["rev-parse", "main"]));
    let (a, g) = pair.run(&["rebase", onto.trim_end()]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    pair.write("a", "x\n");
    pair.both(&["add", "a"]);
    pair
}

/// `rebase --continue` in both, with an editor that keeps the message.
fn continued(pair: &Pair) {
    let mut ours = crate::alt_command();
    ours.current_dir(&pair.alt).env("ALT_NO_DAEMON", "1");
    let mut theirs = alt_testutil::git_command();
    theirs
        .current_dir(&pair.git)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    for side in [&mut ours, &mut theirs] {
        let done = side
            .envs(SIGNING)
            .env("GIT_EDITOR", "true")
            .args(["rebase", "--continue"])
            .output()
            .unwrap();
        ok(done);
    }
}

/// HEAD's last `n` log lines, each without the id it begins with.
fn logged(pair: &Pair, n: &str) -> (String, String) {
    let args = ["reflog", "-n", n];
    let told = |log: String| {
        let after = |line: &str| line.split_once(' ').map(|(_, said)| format!("{said}\n"));
        log.lines().filter_map(after).collect::<String>()
    };
    (
        told(ok(alt(&pair.alt, &args))),
        told(ok(git(&pair.git, &args))),
    )
}

#[test]
fn the_commit_continue_makes_is_logged_as_git_logs_it() {
    let pair = stopped();
    continued(&pair);
    let (ours, theirs) = logged(&pair, "3");
    assert_eq!(ours, theirs);
    assert!(theirs.contains("rebase (continue): s1\n"), "{theirs}");
}

#[test]
fn a_commit_in_place_of_continue_is_logged_as_git_logs_it() {
    let pair = stopped();
    pair.both(&["commit", "-m", "picked"]);
    continued(&pair);
    let (ours, theirs) = logged(&pair, "3");
    assert_eq!(ours, theirs);
    assert!(theirs.contains("commit: picked\n"), "{theirs}");
}

#[test]
fn the_way_back_of_abort_is_logged_as_git_logs_it() {
    let pair = stopped();
    pair.both(&["rebase", "--abort"]);
    let (ours, theirs) = logged(&pair, "2");
    assert_eq!(ours, theirs);
    assert!(
        theirs.starts_with("HEAD@{0}: rebase (abort): returning to refs/heads/side\n"),
        "{theirs}"
    );
}
