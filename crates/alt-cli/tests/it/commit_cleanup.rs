//! The message `commit -m`, `-F` and `--amend` make, cleaned up beside
//! git: `--cleanup`, `commit.cleanup`, the comment string, several `-m`,
//! and the message that is nothing once cleaned up.

use std::io::Write;
use std::path::Path;
use std::process::Output;

use alt_os::process::Stdio;

use crate::like_git::{Pair, SIGNING, alt, git};

/// The message of HEAD as it is stored.
fn message(said: Output) -> String {
    let raw = String::from_utf8(said.stdout).unwrap();
    raw.split_once("\n\n")
        .map(|(_, message)| message.to_owned())
        .unwrap_or_default()
}

/// A change to commit, in both.
fn changed(pair: &Pair, n: &mut u32) {
    *n += 1;
    pair.write("f", &format!("x{n}\n"));
    pair.both(&["add", "f"]);
}

/// `commit` with `args` ends with `code` in both, says the same, and
/// leaves HEAD with the same message.
fn alike(pair: &Pair, n: &mut u32, args: &[&str], code: i32) {
    changed(pair, n);
    let commit: Vec<&str> = ["commit"].iter().chain(args).copied().collect();
    pair.exact(&commit, code);
    let shown = ["cat-file", "-p", "HEAD"];
    let (a, g) = (alt(&pair.alt, &shown), git(&pair.git, &shown));
    assert_eq!(message(a), message(g), "{args:?}");
}

const GIVEN: &str = "  \n\nsubject  \t\n\n\n\nbody line \n# comment\n\t\n\n";

#[test]
fn a_message_given_is_cleaned_up_as_git_cleans_it() {
    let pair = Pair::new();
    let n = &mut 0;
    for mode in [None, Some("verbatim"), Some("whitespace"), Some("strip")] {
        let cleanup = mode.map(|mode| format!("--cleanup={mode}"));
        let args: Vec<&str> = cleanup
            .iter()
            .map(String::as_str)
            .chain(["-m", GIVEN])
            .collect();
        alike(&pair, n, &args, 0);
    }
    alike(&pair, n, &["--cleanup=scissors", "-m", GIVEN], 0);
    alike(&pair, n, &["--cleanup=default", "-m", GIVEN], 0);
    alike(&pair, n, &["--cleanup=bogus", "-m", GIVEN], 128);
    pair.both(&["config", "commit.cleanup", "strip"]);
    alike(&pair, n, &["-m", GIVEN], 0);
    alike(&pair, n, &["--cleanup=verbatim", "-m", GIVEN], 0);
    pair.both(&["config", "commit.cleanup", "verbatim"]);
    alike(&pair, n, &["-m", "no newline"], 0);
    pair.both(&["config", "commit.cleanup", "bogus"]);
    alike(&pair, n, &["-m", "x"], 128);
    pair.both(&["config", "--unset", "commit.cleanup"]);
    alike(
        &pair,
        n,
        &["-m", "one", "-m", "two  ", "--message", "three"],
        0,
    );
    alike(&pair, n, &["-m", "one", "-m", "", "-m", "three"], 0);
}

#[test]
fn a_message_that_is_nothing_once_cleaned_up_is_refused() {
    let pair = Pair::new();
    let n = &mut 0;
    alike(&pair, n, &["-m", "first"], 0);
    alike(&pair, n, &["-m", "   "], 1);
    alike(&pair, n, &["--cleanup=verbatim", "-m", ""], 1);
    alike(&pair, n, &["-m", ""], 1);
    alike(&pair, n, &["-m", "Signed-off-by: x <x@y>\n"], 1);
    alike(&pair, n, &["--cleanup=strip", "-m", "# only a comment"], 1);
    alike(&pair, n, &["--allow-empty-message", "-m", "  "], 0);
    alike(&pair, n, &["--cleanup=verbatim", "-m", " "], 0);
}

#[test]
fn the_comment_string_is_taken_as_git_takes_it() {
    let pair = Pair::new();
    let n = &mut 0;
    pair.both(&["config", "core.commentChar", ";"]);
    alike(
        &pair,
        n,
        &["--cleanup=strip", "-m", "a\n# hash kept\n; semi gone\n"],
        0,
    );
    pair.both(&["config", "core.commentString", "//"]);
    alike(
        &pair,
        n,
        &["--cleanup=strip", "-m", "a\n// gone\n/ kept\n"],
        0,
    );
    pair.both(&["config", "core.commentChar", "auto"]);
    alike(
        &pair,
        n,
        &["--cleanup=strip", "-m", "a\n# kept\n; kept\n"],
        0,
    );
    alike(
        &pair,
        n,
        &["--cleanup=strip", "-m", "a\n; kept\n# end\n"],
        0,
    );
    alike(&pair, n, &["--cleanup=strip", "-m", "a\n@b\n"], 0);
}

/// `commit -F -` with `text` on standard input, in `repo`.
fn from_stdin(command: alt_os::process::Command, repo: &Path, text: &str) -> Output {
    let mut command = command;
    let mut child = command
        .current_dir(repo)
        .envs(SIGNING)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args(["commit", "-F", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn a_message_is_read_from_a_file_or_standard_input() {
    let pair = Pair::new();
    let n = &mut 0;
    let file = pair.alt.parent().unwrap().join("msg");
    std::fs::write(&file, "\n\nfile subject  \n\n\n# kept\nend").unwrap();
    let file = file.to_str().unwrap();
    alike(&pair, n, &["-F", file], 0);
    alike(&pair, n, &["--cleanup=strip", "--file", file], 0);
    alike(&pair, n, &["--cleanup=verbatim", "-F", file], 0);
    alike(&pair, n, &["-F", file, "-m", "both"], 128);
    let missing = pair.alt.parent().unwrap().join("nonexistent");
    alike(&pair, n, &["-F", missing.to_str().unwrap()], 128);
    changed(&pair, n);
    let (mut alt_cmd, git_cmd) = (crate::alt_command(), alt_testutil::git_command());
    alt_cmd.env("ALT_NO_DAEMON", "1");
    let a = from_stdin(alt_cmd, &pair.alt, "from stdin  \n");
    let g = from_stdin(git_cmd, &pair.git, "from stdin  \n");
    let ended = |o: &Output| {
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    };
    assert_eq!(ended(&a), ended(&g));
    assert_eq!(a.status.code(), Some(0));
    // the daemon reads no standard input of the client's, so the client
    // that could be served commits by itself
    changed(&pair, n);
    let mut alt_cmd = crate::alt_command();
    alt_cmd.env("ALT_DAEMON_IDLE_MS", "1500");
    let a = from_stdin(alt_cmd, &pair.alt, "served  \n");
    let g = from_stdin(alt_testutil::git_command(), &pair.git, "served  \n");
    assert_eq!(ended(&a), ended(&g));
}

#[test]
fn an_amended_message_is_cleaned_up_too() {
    let pair = Pair::new();
    let n = &mut 0;
    // a root commit amended is not said to be one
    alike(
        &pair,
        n,
        &["--cleanup=verbatim", "-m", "kept as it is  \n\n"],
        0,
    );
    let amend = |args: &[&str]| {
        let amend: Vec<&str> = ["commit", "--amend"].iter().chain(args).copied().collect();
        pair.exact(&amend, 0);
        let shown = ["cat-file", "-p", "HEAD"];
        let (a, g) = (alt(&pair.alt, &shown), git(&pair.git, &shown));
        assert_eq!(message(a), message(g), "{args:?}");
    };
    amend(&["--no-edit"]);
    amend(&["-m", "amended  "]);
    amend(&["--cleanup=verbatim", "-m", "amended  "]);
    alike(&pair, n, &["-m", "second"], 0);
    amend(&["-m", "second amended  "]);
    let (a, g) = pair.run(&["commit", "--amend", "-m", " "]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
}
