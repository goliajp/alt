//! A detached HEAD entered and left by the daemon of the repository: the
//! same said on stdout and stderr, in the same order, and the same end, as
//! where the command runs by itself.

use std::path::Path;
use std::process::Output;

use super::left::detached_with;
use super::{Both, ended, last_logged};
use crate::like_git::{alt, alt_served, git, ok};

type Ended = (Option<i32>, String, String);

/// Each way into a detached HEAD git has, in turn, each command run by
/// `run`: what each ended with.
fn each_way_in(run: fn(&Path, &[&str]) -> Output) -> Vec<Ended> {
    let both = Both::new();
    let repo = &both.alt;
    let mut said = Vec::new();
    let mut step = |args: &[&str]| {
        let o = run(repo, args);
        said.push(ended(&o));
        said.push((None, last_logged(repo), String::new()));
    };
    both.advise(true);
    for args in [
        &["checkout", "HEAD~1"][..],
        &["checkout", "main"],
        &["checkout", "v1"],
        &["checkout", "v2"],
        &["checkout", "origin/main"],
        &["checkout", "main"],
        &["checkout", "--detach"],
        &["checkout", "main"],
        &["checkout", "--detach", "main"],
        &["checkout", "--detach"],
        &["checkout", "v2"],
        &["switch", "--detach", "HEAD~1"],
        &["checkout", "main"],
    ] {
        step(args);
    }
    both.advise(false);
    ok(alt(repo, &["fetch", "origin", "old"]));
    step(&["checkout", "FETCH_HEAD"]);
    step(&["checkout", "main"]);
    let short = ok(git(&both.git, &["rev-parse", "--short", "v1"]));
    step(&["checkout", "-q", short.trim_end()]);
    step(&["checkout", "main"]);
    both.advise(true);
    step(&["checkout", "-"]);
    said
}

#[test]
fn each_way_in_is_said_by_the_daemon_as_by_the_command() {
    let direct = each_way_in(alt);
    assert!(
        direct.iter().all(|e| e.0.is_none() || e.0 == Some(0)),
        "{direct:?}"
    );
    assert!(
        direct
            .iter()
            .any(|e| e.2.starts_with("Note: switching to 'HEAD~1'.\n"))
    );
    assert_eq!(each_way_in(alt_served), direct);
}

#[test]
fn the_commits_left_behind_are_said_by_the_daemon_as_by_the_command() {
    for made in [0, 1, 2, 5, 6] {
        for advised in [true, false] {
            let left = |run: fn(&Path, &[&str]) -> Output| {
                let pair = detached_with(made);
                let advice = advised.to_string();
                ok(alt(&pair.alt, &["config", "advice.detachedHead", &advice]));
                let said = ended(&run(&pair.alt, &["checkout", "main"]));
                (said, last_logged(&pair.alt))
            };
            let direct = left(alt);
            assert_eq!(direct.0.0, Some(0));
            assert!(
                direct.0.2.ends_with("Switched to branch 'main'\n"),
                "{direct:?}"
            );
            assert_eq!(
                left(alt_served),
                direct,
                "{made} commits, advised {advised}"
            );
        }
    }
}
