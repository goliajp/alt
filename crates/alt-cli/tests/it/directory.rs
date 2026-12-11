//! `-C <dir>` before the command, beside git's.

use crate::like_git::{Pair, alt, fails, git, ok};

#[test]
fn a_command_runs_where_the_directories_before_it_lead() {
    let pair = Pair::new();
    pair.write("d/e/x", "x\n");
    pair.commit_all("c1");
    let outside = pair.alt.parent().unwrap();
    let cases: [&[&str]; 5] = [
        &["-C", "d", "rev-parse", "--show-prefix"],
        &["-C", "d", "-C", "e", "rev-parse", "--show-prefix"],
        &[
            "-C",
            "d/e",
            "-C",
            "..",
            "rev-parse",
            "--show-prefix",
            "HEAD",
        ],
        &["-C", "", "-C", "d", "rev-parse", "--show-prefix"],
        &["-C", "d", "log", "--oneline", "-n", "1"],
    ];
    for args in cases {
        assert!(!pair.same(args).is_empty(), "{args:?}");
    }
    // from outside both, each named in full
    let named = |root: &std::path::Path| root.join("d").to_str().unwrap().to_owned();
    let (a, g) = (named(&pair.alt), named(&pair.git));
    let said = ok(alt(outside, &["-C", &a, "rev-parse", "--show-prefix"]));
    assert_eq!(said, "d/\n");
    let said = ok(git(outside, &["-C", &g, "rev-parse", "--show-prefix"]));
    assert_eq!(said, "d/\n");
    let said = pair.same_failure(&["-C", "nowhere", "status"], 128);
    assert_eq!(
        said,
        "fatal: cannot change to 'nowhere': No such file or directory\n"
    );
    // after the command it is the command's own
    fails(alt(&pair.alt, &["rev-parse", "-C", "d"]), 129);
}

#[test]
fn a_line_that_ends_in_the_option_is_refused_with_the_usage() {
    let pair = Pair::new();
    let said = fails(alt(&pair.alt, &["-C"]), 129);
    let git_said = fails(git(&pair.git, &["-C"]), 129);
    // the usage after the first line is each program's own: git's names
    // git's options, which alt does not all take
    let first = |said: &str| said.lines().next().map(str::to_owned);
    assert_eq!(first(&said), first(&git_said));
    assert_eq!(first(&said).unwrap(), "no directory given for '-C' option");
    assert_eq!(said.lines().nth(1), Some("Usage: alt [OPTIONS] <COMMAND>"));
}

#[test]
fn a_directory_in_no_repository_is_refused_in_gits_words() {
    let pair = Pair::new();
    let said = "fatal: not a git repository (or any of the parent directories): .git\n";
    for args in [
        &["-C", "/", "status"][..],
        &["-C", "/", "log", "-1"],
        &["-C", "/", "rev-parse", "HEAD"],
        &["-C", "/", "rev-parse", "--show-toplevel"],
    ] {
        assert_eq!(pair.same_failure(args, 128), said, "{args:?}");
    }
}
