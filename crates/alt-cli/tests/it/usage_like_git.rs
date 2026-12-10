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

/// An option `log` does not know is refused by the parser as any other
/// command's is. git hands it to the revision walk instead, which ends
/// with 128 and `fatal: unrecognized argument: --nope`.
#[test]
fn an_option_log_does_not_know_is_refused_by_the_parser() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all("first");
    let (said, git_said) = pair.run(&["log", "--nope"]);
    assert_eq!(said.status.code(), Some(129));
    let text = String::from_utf8_lossy(&said.stderr);
    assert!(
        text.starts_with("error: unexpected argument '--nope' found\n"),
        "{text}"
    );
    assert!(!text.contains("fatal:"), "{text}");
    assert_eq!(git_said.status.code(), Some(128));
}
