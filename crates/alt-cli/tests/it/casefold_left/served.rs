//! A command the daemon of the repository runs is refused where the
//! command run by itself is: with the same status and words, and with
//! nothing changed.

use std::path::Path;

use super::spelt::{each, one_file, read, spell};
use super::stopped::Source;
use crate::casefold::folded;
use crate::like_git::{alt, alt_served, heads, index};

/// What a command ended with and said, but for the line that names
/// the request, which is another each time.
fn told(out: &std::process::Output) -> (Option<i32>, String) {
    let said = String::from_utf8_lossy(&out.stderr);
    let said = said.lines().filter(|line| !line.starts_with("request: "));
    (out.status.code(), said.collect::<Vec<_>>().join("\n"))
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_command_the_daemon_runs_is_refused_as_the_command_run_by_itself() {
    each(|| {
        let source = Source::new();
        source.git(&["switch", "-q", "-c", "both"]);
        source.commit(&[("A", "other\n")], "both");
        let (_held, repo) = source.imported("main");
        let state = |repo: &Path| (heads(repo), index(repo), folded(repo));
        let before = state(&repo);
        let commands: [&[&str]; 4] = [
            &["switch", "both"],
            &["merge", "both"],
            &["restore", "--source", "both", "--", "A"],
            &["reset", "both"],
        ];
        for command in commands {
            let words: Vec<String> = command.iter().map(|word| spell(word)).collect();
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            let alone = told(&alt(&repo, &words));
            let served = told(&alt_served(&repo, &words));
            assert_eq!(served, alone, "{command:?}");
            assert_eq!(alone.0, Some(1), "{command:?}: {}", alone.1);
            assert!(alone.1.contains(&one_file()), "{command:?}: {}", alone.1);
            assert_eq!(state(&repo), before, "{command:?}");
            assert_eq!(read(&repo, "a"), "1\n", "{command:?}");
        }
    });
}
