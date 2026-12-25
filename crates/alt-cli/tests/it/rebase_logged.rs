//! What HEAD's log tells of a rebase, beside git's: each step by its
//! word, the commit `--continue` makes where it stopped on a conflict,
//! one the user makes in its place, and the way back of `--abort`.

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
    let (a, g) = pair.run(&["rebase", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    pair.write("a", "x\n");
    pair.both(&["add", "a"]);
    pair
}

/// `args` in both, with an editor that keeps each message, and the list
/// of steps edited by the `sed` script `sequence` where there is one.
fn edited(pair: &Pair, args: &[&str], sequence: Option<&str>) {
    let mut ours = crate::alt_command();
    ours.current_dir(&pair.alt).env("ALT_NO_DAEMON", "1");
    let mut theirs = alt_testutil::git_command();
    theirs
        .current_dir(&pair.git)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    let sequence = sequence.map(|script| format!("sed -i.bak -e '{script}'"));
    for side in [&mut ours, &mut theirs] {
        side.envs(SIGNING).env("GIT_EDITOR", "true").args(args);
        if let Some(sequence) = &sequence {
            side.env("GIT_SEQUENCE_EDITOR", sequence);
        }
        ok(side.output().unwrap());
    }
}

/// `rebase --continue` in both, with an editor that keeps the message.
fn continued(pair: &Pair) {
    edited(pair, &["rebase", "--continue"], None);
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
    assert!(
        theirs.ends_with("rebase (start): checkout main\n"),
        "{theirs}"
    );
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

/// `side` off c1 with s1 to s4, each changing `b`, and c2 on `main`,
/// which changes `a`.
fn four() -> Pair {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.write("b", "1\n");
    pair.commit_all("c1");
    pair.both(&["branch", "side"]);
    pair.write("a", "2\n");
    pair.commit_all("c2");
    pair.both(&["switch", "side"]);
    for i in 1..=4 {
        pair.write("b", &format!("s{i}\n"));
        pair.commit_all(&format!("s{i}"));
    }
    pair
}

#[test]
fn a_squash_a_fixup_and_a_reword_are_logged_by_their_words_as_git_logs_them() {
    for (script, word) in [
        ("2s/^pick/squash/", "squash"),
        ("2s/^pick/fixup/", "fixup"),
        ("1s/^pick/reword/", "reword"),
    ] {
        let pair = four();
        edited(&pair, &["rebase", "-i", "main"], Some(script));
        let (ours, theirs) = logged(&pair, "6");
        assert_eq!(ours, theirs, "{word}");
        assert!(
            theirs.contains(&format!("rebase ({word}): s1\n")),
            "{theirs}"
        );
    }
}

#[test]
fn a_merge_made_again_and_a_reset_to_a_label_are_logged_as_git_logs_them() {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    pair.both(&["branch", "side"]);
    pair.write("a", "2\n");
    pair.commit_all("c2");
    pair.both(&["switch", "side"]);
    pair.both(&["switch", "-c", "t"]);
    pair.write("t", "t\n");
    pair.commit_all("t1");
    pair.both(&["switch", "side"]);
    pair.write("s", "s\n");
    pair.commit_all("s1");
    pair.merge_at("t", 1_700_000_000);
    pair.both(&["rebase", "-r", "main"]);
    let (ours, theirs) = logged(&pair, "6");
    assert_eq!(ours, theirs);
    assert!(theirs.contains("rebase (reset): 'onto'\n"), "{theirs}");
    assert!(theirs.contains("rebase (merge): "), "{theirs}");
}
