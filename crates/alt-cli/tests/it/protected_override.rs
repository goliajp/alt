//! A command the caller's `ALT_PROTECTED_OVERRIDE` lets past the
//! protection of a flow branch says so in the op log: every ref
//! transaction it makes is marked, and nothing else is.

use std::path::Path;
use std::process::Output;

fn alt(repo: &Path, args: &[&str], overriding: bool) -> Output {
    let mut alt = crate::alt_command();
    alt.current_dir(repo).env("ALT_NO_DAEMON", "1").args(args);
    if overriding {
        alt.env("ALT_PROTECTED_OVERRIDE", "1");
    }
    alt.output().unwrap()
}

fn ok(repo: &Path, args: &[&str], overriding: bool) -> String {
    let done = alt(repo, args, overriding);
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{args:?}: {said}");
    String::from_utf8(done.stdout).unwrap()
}

/// The verbs of the latest `count` ops, each with whether it is marked,
/// read from the JSON listing; the listing for a reader agrees.
fn latest(repo: &Path, count: usize) -> Vec<(String, bool)> {
    let n = count.to_string();
    let json = ok(repo, &["op-log", "--json", "-n", &n], false);
    let listed: alt_json::Value = alt_json::from_str(&json).unwrap();
    let ops = listed["ops"].as_array().unwrap();
    let verbs: Vec<(String, bool)> = ops
        .iter()
        .map(|op| {
            let marked = op.get("protected_override").and_then(|mark| mark.as_bool());
            (
                op["verb"].as_str().unwrap().to_owned(),
                marked == Some(true),
            )
        })
        .collect();
    let lines = ok(repo, &["op-log", "-n", &n], false);
    let heads = lines.lines().filter(|line| !line.starts_with("  "));
    let marked: Vec<bool> = heads
        .map(|line| line.ends_with(" protected-override"))
        .collect();
    let json_marked: Vec<bool> = verbs.iter().map(|verb| verb.1).collect();
    assert_eq!(marked, json_marked, "{lines}\n{json}");
    verbs
}

/// The verbs among the latest ops that are marked, the latest first.
fn marked(repo: &Path, count: usize) -> Vec<String> {
    let latest = latest(repo, count).into_iter();
    latest.filter(|verb| verb.1).map(|verb| verb.0).collect()
}

#[test]
fn what_the_override_lets_through_is_marked_in_the_op_log() {
    let dir = alt_os::temp::tempdir().unwrap();
    let repo = dir.path();
    ok(repo, &["init", "."], false);
    std::fs::write(repo.join("a"), "a\n").unwrap();
    ok(repo, &["add", "a"], false);
    // before flow is set up nothing is protected, and nothing is marked
    ok(repo, &["commit", "-m", "base"], true);
    ok(repo, &["flow", "init"], true);
    ok(repo, &["switch", "-c", "feature/x"], true);
    std::fs::write(repo.join("x"), "x\n").unwrap();
    ok(repo, &["add", "x"], true);
    ok(repo, &["commit", "-m", "x"], true);
    ok(repo, &["switch", "develop"], true);
    assert_eq!(marked(repo, 100), [""; 0]);

    // on develop a commit is refused, and with the override made and marked
    std::fs::write(repo.join("b"), "b\n").unwrap();
    ok(repo, &["add", "b"], false);
    let refused = alt(repo, &["commit", "-m", "direct"], false);
    assert_eq!(refused.status.code(), Some(1));
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(
        said.contains("refusing to commit directly on protected branch 'develop'"),
        "{said}"
    );
    assert_eq!(marked(repo, 100), [""; 0]);
    ok(repo, &["commit", "-m", "direct"], true);
    assert_eq!(marked(repo, 100), ["commit"]);

    let before = latest(repo, 100).len();
    assert_eq!(
        alt(repo, &["merge", "--no-ff", "feature/x"], false)
            .status
            .code(),
        Some(1)
    );
    ok(
        repo,
        &["merge", "--no-ff", "-m", "merged", "feature/x"],
        true,
    );
    let made = latest(repo, 100).len() - before;
    assert_eq!(marked(repo, made), ["merge"]);

    // a branch that is not protected is not marked, whatever the caller sets
    ok(repo, &["switch", "feature/x"], true);
    std::fs::write(repo.join("y"), "y\n").unwrap();
    ok(repo, &["add", "y"], true);
    let before = latest(repo, 100).len();
    ok(repo, &["commit", "-m", "y"], true);
    let made = latest(repo, 100).len() - before;
    assert_eq!(marked(repo, made), [""; 0]);

    // moving the protected branch from elsewhere is refused and marked alike
    let refused = alt(repo, &["branch", "-f", "develop", "feature/x"], false);
    assert_eq!(refused.status.code(), Some(1));
    let before = latest(repo, 100).len();
    ok(repo, &["branch", "-f", "develop", "feature/x"], true);
    let made = latest(repo, 100).len() - before;
    assert_eq!(marked(repo, made), ["branch"]);
}
