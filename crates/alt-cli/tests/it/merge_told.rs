//! What a merge that moves the branch says, beside git: `Updating` and
//! `Fast-forward`, or the strategy that made the commit, then how much
//! changed, as `-q`, `--stat`, `-n`, `--compact-summary` and
//! `merge.stat` ask.

use crate::like_git::{Pair, alt, git, ok};

/// `main` at `base`, and `side` two commits on, which changes a line and
/// the mode of `f`, makes `added` and `big`, deletes `gone` and renames
/// `mv1` to `mv2`.
fn history() -> Pair {
    let pair = Pair::new();
    pair.write("f", "a\nb\nc\n");
    pair.write("gone", "x\n");
    pair.write("mv1", "m\n");
    pair.commit_all("base");
    pair.both(&["tag", "base"]);
    pair.both(&["switch", "-c", "side"]);
    pair.write("f", "a\nB\nc\nd\n");
    pair.write("added", "new\n");
    pair.remove("gone");
    pair.both(&["mv", "mv1", "mv2"]);
    #[cfg(unix)]
    for root in [&pair.alt, &pair.git] {
        use std::os::unix::fs::PermissionsExt;
        let exe = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(root.join("f"), exe).unwrap();
    }
    pair.commit_all("side");
    let big: String = (1..=30).map(|n| format!("l{n}\n")).collect();
    pair.write("big", &big);
    pair.commit_all("big");
    pair.both(&["switch", "main"]);
    pair
}

/// `args` in both says the same and ends well; then `main` is put back
/// at `back`.
fn said_alike(pair: &Pair, args: &[&str], back: &str) {
    pair.exact(args, 0);
    pair.both(&["reset", "-q", "--hard", back]);
}

#[test]
fn a_fast_forward_says_where_it_went_and_how_much_changed() {
    let pair = history();
    for args in [
        &["merge", "side"][..],
        &["merge", "-q", "side"],
        &["merge", "--stat", "side"],
        &["merge", "--summary", "side"],
        &["merge", "-n", "side"],
        &["merge", "--no-stat", "side"],
        &["merge", "--compact-summary", "side"],
        &["merge", "-m", "msg", "side"],
    ] {
        said_alike(&pair, args, "base");
    }
    for (key, value) in [
        ("merge.stat", "false"),
        ("merge.stat", "compact"),
        ("merge.stat", "1"),
        ("merge.stat", "off"),
        ("merge.diffstat", "true"),
    ] {
        pair.both(&["config", key, value]);
        said_alike(&pair, &["merge", "side"], "base");
        said_alike(&pair, &["merge", "--stat", "side"], "base");
        pair.both(&["config", "--unset", key]);
    }
    // nothing to merge says so but where quiet
    pair.both(&["merge", "-q", "side"]);
    assert_eq!(pair.exact(&["merge", "side~1"], 0), "Already up to date.\n");
    assert_eq!(pair.exact(&["merge", "-q", "side~1"], 0), "");
}

#[test]
fn a_merge_commit_says_how_much_it_brought() {
    let pair = history();
    pair.write("o2", "other\n");
    pair.commit_all("other");
    for args in [
        &["merge", "side"][..],
        &["merge", "--no-ff", "side"],
        &["merge", "-q", "--no-ff", "side"],
        &["merge", "--compact-summary", "side"],
        &["merge", "-n", "side"],
    ] {
        said_alike(&pair, args, "HEAD~1");
    }
    // a fast-forward that makes a commit all the same
    pair.both(&["reset", "-q", "--hard", "base"]);
    said_alike(&pair, &["merge", "--no-ff", "side~1"], "base");
    let logged = |o| ok(o);
    pair.both(&["merge", "-q", "side"]);
    assert_eq!(
        logged(alt(&pair.alt, &["reflog", "-n", "1"])),
        logged(git(&pair.git, &["reflog", "-n", "1"]))
    );
}

#[test]
fn a_merge_that_stops_says_so_though_quiet() {
    let pair = history();
    pair.write("f", "a\nZ\nc\n");
    pair.commit_all("conflicting");
    // quiet or not, each says the same of the conflict and ends with 1
    let said = |args: &[&str]| {
        let (a, g) = pair.run(args);
        pair.both(&["merge", "--abort"]);
        let text = |o: &std::process::Output| String::from_utf8_lossy(&o.stdout).into_owned();
        ((a.status.code(), text(&a)), (g.status.code(), text(&g)))
    };
    let (alt_quiet, git_quiet) = said(&["merge", "-q", "side"]);
    let (alt_loud, git_loud) = said(&["merge", "side"]);
    assert_eq!(alt_quiet, alt_loud);
    assert_eq!(git_quiet, git_loud);
    assert_eq!(alt_quiet, git_quiet);
    assert_eq!(alt_quiet.0, Some(1));
    assert!(
        alt_quiet
            .1
            .starts_with("Auto-merging f\nCONFLICT (content): Merge conflict in f\n")
    );
}
