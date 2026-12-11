//! A command line the parser cannot take ends as git's does: with status
//! 129 and the parser's own words, first an `error:` line, never one of
//! `fatal:`.

use crate::like_git::Pair;

#[test]
fn a_command_line_not_taken_ends_with_129_and_an_error_line() {
    let pair = Pair::new();
    for args in [
        &["status", "--nope"][..],
        &["commit", "--nope"],
        &["branch", "--nope"],
        &["remote", "--nope"],
        &["ls-files", "--nope"],
    ] {
        let (said, git_said) = pair.run(args);
        assert_eq!(said.status.code(), Some(129), "{args:?}");
        assert_eq!(git_said.status.code(), Some(129), "{args:?}");
        let text = String::from_utf8_lossy(&said.stderr);
        assert!(text.starts_with("error: "), "{args:?}: {text}");
        assert!(!text.contains("fatal:"), "{args:?}: {text}");
        assert!(said.stdout.is_empty(), "{args:?}");
    }
}

/// An option `log`, `show` or `reflog` does not know is handed by git to
/// its walk of the history, which ends with 128 and names the option: the
/// whole word of a long one, the letter of a short one.
#[test]
fn an_option_a_walk_of_the_history_does_not_know_ends_as_git_ends_it() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all("first");
    for args in [
        &["log", "--nope"][..],
        &["log", "--oneline", "--nope=3"],
        &["log", "-pQ"],
        &["show", "--nope"],
        &["reflog", "-Q"],
    ] {
        let (said, git_said) = pair.run(args);
        assert_eq!(git_said.status.code(), Some(128), "{args:?}");
        assert_eq!(said.status.code(), Some(128), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&said.stderr),
            String::from_utf8_lossy(&git_said.stderr),
            "{args:?}"
        );
        assert!(said.stdout.is_empty(), "{args:?}");
    }
}
