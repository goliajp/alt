//! Forms a script moved over from git names refs by: `push <remote> HEAD`,
//! a tag pushed by name and by `--tags` at once, a destination named
//! twice, and `fetch <remote> <branch>`, beside git's.

use std::path::Path;
use std::process::Output;

use crate::like_git::{Pair, alt, git, ok};
use crate::push_forms::served;

#[test]
fn a_push_of_head_goes_where_git_sends_it() {
    let s = served();
    let said = s.same(&["push", "origin", "HEAD"], 0);
    assert!(said.ends_with("  HEAD -> main\n"), "{said}");
    s.same(&["push", "-n", "origin", "HEAD:f2"], 0);
    let said = s.same(&["push", "origin", "HEAD:f2"], 0);
    assert!(said.ends_with("  HEAD -> f2\n"), "{said}");
    s.pair.both(&["switch", "-q", "-c", "topic"]);
    let said = s.same(&["push", "-u", "origin", "HEAD"], 0);
    assert!(
        said.ends_with(" * [new branch]      HEAD -> topic\n"),
        "{said}"
    );
    s.pair.same(&["rev-parse", "--abbrev-ref", "topic@{u}"]);
    s.assert_same_servers();
}

#[test]
fn a_tag_named_and_pushed_by_tags_goes_once_and_a_ref_named_twice_is_refused() {
    let s = served();
    let said = s.same(&["push", "origin", "v1", "--tags"], 0);
    let tags = " * [new tag]         v1 -> v1\n * [new tag]         v2 -> v2\n";
    assert_eq!(said, format!("To <url>\n{tags}"));
    let said = s.same(&["push", "origin", "main", "main"], 1);
    let twice = "error: dst ref refs/heads/main receives from more than one src\n";
    assert_eq!(
        said,
        format!("{twice}error: failed to push some refs to '<url>'\n")
    );
    s.assert_same_servers();
}

/// What git said of a fetch, but for the lines of what went to
/// FETCH_HEAD, which alt does not write, and the line of where it was
/// fetched from where nothing else is left.
fn without_fetch_head(said: &str) -> String {
    let lines: Vec<&str> = said
        .split_inclusive('\n')
        .filter(|line| !line.ends_with("-> FETCH_HEAD\n"))
        .collect();
    match lines[..] {
        [from] if from.starts_with("From ") => String::new(),
        _ => lines.concat(),
    }
}

#[test]
fn a_fetch_of_a_branch_by_name_takes_it_as_git_does() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    let dir = pair.alt.parent().unwrap();
    ok(alt(dir, &["clone", "-q", "git", "a"]));
    ok(git(dir, &["clone", "-q", "git", "g"]));
    let (a, g) = (dir.join("a"), dir.join("g"));
    std::fs::write(pair.git.join("b"), "b\n").unwrap();
    ok(git(&pair.git, &["add", "b"]));
    ok(git(&pair.git, &["commit", "-q", "-m", "b"]));
    ok(git(&pair.git, &["branch", "late"]));
    ok(git(&pair.git, &["branch", "left"]));
    let fetched = |args: &[&str], code: i32| {
        let (made, given): (Output, Output) = (alt(&a, args), git(&g, args));
        let said = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(made.status.code(), Some(code), "{args:?} {}", said(&made));
        assert_eq!(given.status.code(), Some(code), "{args:?} {}", said(&given));
        let mine = crate::like_git::told(&said(&made)).to_owned();
        assert_eq!(mine, without_fetch_head(&said(&given)), "{args:?}");
        mine
    };
    let said = fetched(&["fetch", "origin", "main"], 0);
    assert!(said.ends_with("  main       -> origin/main\n"), "{said}");
    assert_eq!(fetched(&["fetch", "origin", "main"], 0), "");
    let said = fetched(&["fetch", "origin", "late"], 0);
    assert!(
        said.ends_with(" * [new branch]      late       -> origin/late\n"),
        "{said}"
    );
    let said = fetched(&["fetch", "origin", "nope"], 128);
    assert_eq!(said, "fatal: couldn't find remote ref nope\n");
    for name in ["origin/main", "origin/late"] {
        let at = |at: &Path, run: fn(&Path, &[&str]) -> Output| ok(run(at, &["rev-parse", name]));
        assert_eq!(at(&a, alt), at(&g, git), "{name}");
    }
    // only the branch named was taken
    let left = alt(&a, &["rev-parse", "--verify", "-q", "origin/left"]);
    assert_eq!(left.status.code(), Some(1));
}
