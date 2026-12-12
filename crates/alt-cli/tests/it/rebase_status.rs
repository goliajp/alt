//! What the status of a rebase under way says beside git's: the steps it
//! did and has still to do, where it stands, and how to go on, with
//! git's hints and without them.

use crate::like_git::{Pair, alt, git, ok};

/// The first paragraph of the status in both, with `config` given.
fn heading(pair: &Pair, config: &[&str]) -> (String, String) {
    let first = |text: String| {
        let lines = text.lines().take_while(|line| !line.is_empty());
        lines.map(|line| format!("{line}\n")).collect::<String>()
    };
    let args: Vec<&str> = config.iter().copied().chain(["status"]).collect();
    (
        first(ok(alt(&pair.alt, &args))),
        first(ok(git(&pair.git, &args))),
    )
}

/// The heading is alike in both, with git's hints and without them.
fn alike(pair: &Pair) -> String {
    let (ours, theirs) = heading(pair, &[]);
    assert_eq!(ours, theirs);
    let quiet = ["-c", "advice.statusHints=false"];
    let (quiet_ours, quiet_theirs) = heading(pair, &quiet);
    assert_eq!(quiet_ours, quiet_theirs);
    theirs
}

/// `side` off c1 with s1 to s6, of which s4 changes `a` as c2 on `main`
/// does, and the rebase of `side` onto `main` stopped on s4 in both.
fn stopped_on_the_fourth() -> Pair {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    pair.both(&["branch", "side"]);
    pair.write("a", "2\n");
    pair.commit_all("c2");
    pair.both(&["switch", "side"]);
    for i in 1..=6 {
        match i {
            4 => pair.write("a", "s\n"),
            _ => pair.write(&format!("s{i}"), "s\n"),
        }
        pair.commit_all(&format!("s{i}"));
    }
    let (a, g) = pair.run(&["rebase", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    pair
}

#[test]
fn a_rebase_stopped_midway_lists_the_last_steps_done_and_the_next_as_git_does() {
    let pair = stopped_on_the_fourth();
    let said = alike(&pair);
    assert!(
        said.contains("Last commands done (4 commands done):"),
        "{said}"
    );
    assert!(
        said.contains("Next commands to do (2 remaining commands):"),
        "{said}"
    );
    // resolved, it waits to be gone on with
    pair.write("a", "x\n");
    pair.both(&["add", "a"]);
    let said = alike(&pair);
    assert!(said.contains("all conflicts fixed"), "{said}");
}

#[test]
fn a_rebase_stopped_on_a_command_that_failed_says_it_is_editing_a_commit() {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    pair.both(&["switch", "-c", "side"]);
    for i in 1..=3 {
        pair.write(&format!("s{i}"), "s\n");
        pair.commit_all(&format!("s{i}"));
    }
    pair.both(&["switch", "main"]);
    pair.write("m", "m\n");
    pair.commit_all("c2");
    pair.both(&["switch", "side"]);
    let (a, g) = pair.run(&["rebase", "-x", "test -f ok", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    let said = alike(&pair);
    assert!(said.contains("exec test -f ok"), "{said}");
    assert!(
        said.contains("You are currently editing a commit"),
        "{said}"
    );
}

#[test]
fn a_rebase_that_merges_again_lists_its_labels_resets_and_merges_as_git_does() {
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
    pair.write("u", "u\n");
    pair.commit_all("s2");
    let (a, g) = pair.run(&["rebase", "-r", "-x", "test -f ok", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    alike(&pair);
}
