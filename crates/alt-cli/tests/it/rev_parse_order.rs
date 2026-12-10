//! `alt rev-parse` with several options, beside git: what each prints
//! comes out in the order they were given, and a short id is of one
//! revision.

use std::path::Path;

use crate::like_git::{Pair, alt, alt_served, git, ok};

fn history() -> Pair {
    let pair = Pair::new();
    pair.write("d/x", "x\n");
    pair.commit_all_at("c1", 1_700_000_001);
    pair.write("a", "a\n");
    pair.commit_all_at("c2", 1_700_000_002);
    pair
}

/// What was printed, with the root of the tree it was run in named alike
/// for both.
fn printed(out: std::process::Output, root: &Path) -> String {
    let text = ok(out);
    let root = root.canonicalize().unwrap();
    text.replace(root.to_str().unwrap(), "<root>")
}

#[test]
fn what_the_options_print_comes_in_the_order_they_were_given() {
    let pair = history();
    let lines: [&[&str]; 7] = [
        &["-C", "d", "rev-parse", "--show-prefix", "--show-toplevel"],
        &["-C", "d", "rev-parse", "--show-toplevel", "--show-prefix"],
        &["rev-parse", "--is-inside-work-tree", "--show-toplevel"],
        &["rev-parse", "--show-toplevel", "--is-inside-work-tree"],
        &["rev-parse", "HEAD", "--show-toplevel"],
        &[
            "rev-parse",
            "--show-toplevel",
            "HEAD",
            "--show-prefix",
            "HEAD~1",
        ],
        &[
            "rev-parse",
            "--show-toplevel",
            "--verify",
            "HEAD",
            "--show-prefix",
        ],
    ];
    for args in lines {
        let said = printed(alt(&pair.alt, args), &pair.alt);
        assert_eq!(said, printed(git(&pair.git, args), &pair.git), "{args:?}");
        assert!(said.lines().count() > 1, "{args:?}: {said}");
        // the daemon reads the same words in the same order
        assert_eq!(
            printed(alt_served(&pair.alt, args), &pair.alt),
            said,
            "{args:?}"
        );
    }
}

#[test]
fn a_short_id_is_of_one_revision() {
    let pair = history();
    for args in [
        &["rev-parse", "--short", "HEAD~1", "HEAD"][..],
        &["rev-parse", "--short"],
        &["rev-parse", "--short=10", "HEAD", "HEAD"],
    ] {
        let said = pair.same_failure(args, 128);
        assert_eq!(said, "fatal: Needed a single revision\n", "{args:?}");
    }
    assert_eq!(pair.same(&["rev-parse", "--short", "HEAD"]).len(), 8);
    let said = pair.same(&["rev-parse", "--show-prefix", "--short", "HEAD"]);
    assert_eq!(said.lines().count(), 2, "{said}");
}

/// The status, what is printed with the root and the directory the
/// repository is kept in named alike for both, and the first line said on
/// stderr.
fn ended(out: std::process::Output, root: &Path) -> (Option<i32>, String, String) {
    let root = root.canonicalize().unwrap();
    let text = String::from_utf8_lossy(&out.stdout)
        .replace(root.to_str().unwrap(), "<root>")
        .replace(".alt", ".git");
    let said = String::from_utf8_lossy(&out.stderr);
    (
        out.status.code(),
        text,
        said.lines().next().unwrap_or("").to_owned(),
    )
}

#[test]
fn an_option_holds_from_where_it_is_given() {
    let pair = history();
    let lines: [&[&str]; 20] = [
        &["rev-parse", "HEAD", "--short"],
        &["rev-parse", "HEAD", "--verify"],
        &["rev-parse", "HEAD", "--short", "HEAD"],
        &["rev-parse", "HEAD", "--abbrev-ref", "HEAD"],
        &["rev-parse", "--abbrev-ref", "HEAD", "--short", "HEAD"],
        &["rev-parse", "--short", "HEAD", "--abbrev-ref", "HEAD"],
        &[
            "rev-parse",
            "--git-dir",
            "--path-format=absolute",
            "--git-dir",
        ],
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--path-format=relative",
            "--git-dir",
        ],
        &["rev-parse", "--verify", "HEAD", "--git-dir", "HEAD"],
        &["rev-parse", "--verify", "nosuch", "-q"],
        &["rev-parse", "--verify", "HEAD:nope"],
        &["rev-parse", "HEAD:nope", "--verify"],
        &["rev-parse", ":nope"],
        &["rev-parse", "--verify", "-q", "@{u}"],
        &["rev-parse", "--verify", "@{u}"],
        &["rev-parse", "--verify", "--abbrev-ref", "HEAD"],
        &["rev-parse", "--short=4", "--short", "HEAD"],
        &["rev-parse", "--short", "--short=5", "HEAD"],
        &["rev-parse", "--show-toplevel", "--show-toplevel"],
        &["rev-parse", "--abbrev-ref", "--abbrev-ref", "HEAD"],
    ];
    for args in lines {
        assert_eq!(
            ended(alt(&pair.alt, args), &pair.alt),
            ended(git(&pair.git, args), &pair.git),
            "{args:?}"
        );
    }
}

#[test]
fn a_quiet_verify_without_one_revision_says_nothing() {
    let pair = history();
    for args in [
        &["rev-parse", "--verify", "-q"][..],
        &["rev-parse", "--verify", "-q", "HEAD", "HEAD"],
        &["rev-parse", "--verify", "-q", "nosuch", "HEAD"],
        &["rev-parse", "-q", "--short", "HEAD~1", "HEAD"],
        &["rev-parse", "--verify", "-q", "HEAD:nope"],
        &["rev-parse", "-q", "-q", "--verify", "--verify", "nosuch"],
    ] {
        let (said, git_said) = pair.run(args);
        assert_eq!(
            (said.status.code(), git_said.status.code()),
            (Some(1), Some(1)),
            "{args:?}"
        );
        assert!(
            said.stdout.is_empty() && said.stderr.is_empty(),
            "{args:?}: {said:?}"
        );
        assert!(
            git_said.stdout.is_empty() && git_said.stderr.is_empty(),
            "{args:?}"
        );
    }
}
