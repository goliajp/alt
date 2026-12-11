//! `alt push` of refs a remote has, beside git's: a tag there, a branch
//! the push does not lead on from, a value there that is not here, what
//! is forced, and the remote-tracking refs of what the remote already
//! has.

use std::path::Path;

use crate::like_git::{alt, git, ok, told};
use crate::push_forms::{Served, served};

/// The same push in both ends with `code`, prints the same on stdout and
/// says on stderr just what git says, the address of each server put as
/// `<url>`, but for alt's line naming its request; what git said.
fn exact(s: &Served, args: &[&str], code: i32) -> String {
    let (a, g) = (alt(&s.pair.alt, args), git(&s.pair.git, args));
    let text = |bytes: &[u8], url: &str| String::from_utf8_lossy(bytes).replace(url, "<url>");
    let (a_said, g_said) = (text(&a.stderr, &s.urls[0]), text(&g.stderr, &s.urls[1]));
    assert_eq!(a.status.code(), Some(code), "{args:?}: {a_said}");
    assert_eq!(g.status.code(), Some(code), "{args:?}: {g_said}");
    assert_eq!(a.stdout, g.stdout, "{args:?}");
    assert_eq!(told(&a_said), g_said, "{args:?}");
    g_said
}

/// Has both servers' `main` at what `main` is on the git side, pushed by
/// path, so that no remote-tracking ref here knows of it.
fn moved_behind_the_back(s: &Served) {
    for server in &s.servers {
        let to = server.to_str().unwrap();
        ok(git(&s.pair.git, &["push", "-q", to, "main"]));
    }
}

const ALREADY_EXISTS: &str = "\
hint: Updates were rejected because the tag already exists in the remote.\n";

#[test]
fn a_tag_the_remote_has_is_refused_unless_forced_as_git_refuses_it() {
    let s = served();
    exact(&s, &["push", "--tags", "origin"], 0);
    s.pair.write("a", "a\nb\nc\n");
    s.pair.commit_all_at("third", 1_700_000_003);
    s.pair.both(&["tag", "-f", "v1"]);
    s.pair.both(&["tag", "-f", "-a", "-m", "again", "v2"]);
    let refused = |names: &[&str]| {
        let lines: String = names
            .iter()
            .map(|n| format!(" ! [rejected]        {n} -> {n} (already exists)\n"))
            .collect();
        let failed = "error: failed to push some refs to '<url>'\n";
        format!("To <url>\n{lines}{failed}{ALREADY_EXISTS}")
    };
    for args in [
        &["push", "-n", "--tags", "origin"][..],
        &["push", "--tags", "origin"],
    ] {
        assert_eq!(exact(&s, args, 1), refused(&["v1", "v2"]));
    }
    assert_eq!(exact(&s, &["push", "origin", "v1"], 1), refused(&["v1"]));
    assert_eq!(
        exact(&s, &["push", "origin", "refs/tags/v2"], 1),
        refused(&["v2"])
    );
    s.assert_same_servers();
    let listed = ok(git(&s.servers[0], &["rev-parse", "v1"]));
    assert_ne!(listed, s.told(&["rev-parse", "v1"]));
    // a tag the remote has goes only forced, and says so
    for args in [
        &["push", "-n", "origin", "+v1"][..],
        &["push", "origin", "+v1"],
    ] {
        let said = exact(&s, args, 0);
        assert!(said.ends_with(" v1 -> v1 (forced update)\n"), "{said}");
        assert!(said.starts_with("To <url>\n + "), "{said}");
    }
    let said = exact(&s, &["push", "-f", "--tags", "origin"], 0);
    assert!(said.ends_with(" v2 -> v2 (forced update)\n"), "{said}");
    s.assert_same_servers();
}

#[test]
fn a_branch_a_push_does_not_lead_on_from_is_refused_unless_forced_as_git_has_it() {
    let s = served();
    exact(&s, &["push", "origin", "main", "main:f2"], 0);
    s.pair.both(&["branch", "old", "main~1"]);
    let behind = |dst: &str, hint: &str| {
        format!(
            "To <url>\n ! [rejected]        old -> {dst} (non-fast-forward)\n\
             error: failed to push some refs to '<url>'\n{hint}"
        )
    };
    let current = "\
hint: Updates were rejected because the tip of your current branch is behind
hint: its remote counterpart. If you want to integrate the remote changes,
hint: use 'git pull' before pushing again.
hint: See the 'Note about fast-forwards' in 'git push --help' for details.
";
    let other = "\
hint: Updates were rejected because a pushed branch tip is behind its remote
hint: counterpart. If you want to integrate the remote changes, use 'git pull'
hint: before pushing again.
hint: See the 'Note about fast-forwards' in 'git push --help' for details.
";
    for args in [
        &["push", "-n", "origin", "old:main"][..],
        &["push", "origin", "old:main"],
    ] {
        assert_eq!(exact(&s, args, 1), behind("main", current));
    }
    assert_eq!(
        exact(&s, &["push", "origin", "old:f2"], 1),
        behind("f2", other)
    );
    // what goes through goes, before what is refused is said
    let said = exact(&s, &["push", "origin", "old:main", "feat"], 1);
    assert!(
        said.starts_with("To <url>\n * [new branch]      feat -> feat\n ! [rejected]  "),
        "{said}"
    );
    s.assert_same_servers();
    for args in [
        &["push", "-n", "origin", "+old:main"][..],
        &["push", "origin", "+old:main"],
    ] {
        let said = exact(&s, args, 0);
        assert!(said.ends_with(" old -> main (forced update)\n"), "{said}");
    }
    exact(&s, &["push", "-f", "origin", "old:f2"], 0);
    s.assert_same_servers();
}

#[test]
fn a_value_the_remote_has_and_this_side_has_not_is_refused_as_git_refuses_it() {
    let s = served();
    for server in &s.servers {
        let other = s.pair.alt.parent().unwrap().join("other");
        let cloned = alt_testutil::git_command()
            .args(["clone", "-q"])
            .arg(server)
            .arg(&other)
            .output()
            .unwrap();
        ok(cloned);
        std::fs::write(other.join("b"), "b\n").unwrap();
        ok(git(&other, &["add", "b"]));
        ok(git(&other, &["commit", "-q", "-m", "elsewhere"]));
        ok(git(&other, &["push", "-q", "origin", "main"]));
        std::fs::remove_dir_all(&other).unwrap();
    }
    let said = exact(&s, &["push", "origin", "main"], 1);
    let hint = "\
hint: Updates were rejected because the remote contains work that you do not
hint: have locally. This is usually caused by another repository pushing to
hint: the same ref. If you want to integrate the remote changes, use
hint: 'git pull' before pushing again.
hint: See the 'Note about fast-forwards' in 'git push --help' for details.
";
    assert_eq!(
        said,
        format!(
            "To <url>\n ! [rejected]        main -> main (fetch first)\n\
             error: failed to push some refs to '<url>'\n{hint}"
        )
    );
}

#[test]
fn a_push_of_what_the_remote_has_moves_the_remote_tracking_ref_as_git_moves_it() {
    let s = served();
    moved_behind_the_back(&s);
    let tracked = |side: &Path| ok(git_or_alt(&s, side, &["rev-parse", "origin/main"]));
    let main = s.told(&["rev-parse", "main"]);
    assert_ne!(tracked(&s.pair.alt), main);
    for args in [
        &["push", "-n", "origin", "main"][..],
        &["push", "origin", "main"],
    ] {
        assert_eq!(exact(&s, args, 0), "Everything up-to-date\n");
    }
    assert_eq!(tracked(&s.pair.alt), main);
    assert_eq!(tracked(&s.pair.git), main);
    let said = exact(&s, &["push", "-u", "origin", "main"], 0);
    assert_eq!(said, "Everything up-to-date\n");
    s.pair.same(&["status", "-sb"]);
    assert_eq!(s.told(&["status", "-sb"]), "## main...origin/main\n");
}

fn git_or_alt(s: &Served, side: &Path, args: &[&str]) -> std::process::Output {
    match side == s.pair.alt {
        true => alt(side, args),
        false => git(side, args),
    }
}

#[test]
fn push_u_as_json_writes_json_alone_on_stdout() {
    let s = served();
    for args in [
        &["push", "-u", "origin", "feat", "--json"][..],
        &["push", "-u", "origin", "feat", "--json"],
        &["push", "-u", "origin", "main", "f2", "--json"],
    ] {
        let out = ok(alt(&s.pair.alt, args));
        let parsed: alt_json::Value =
            alt_json::from_slice(out.as_bytes()).unwrap_or_else(|e| panic!("{args:?}: {e}: {out}"));
        assert!(parsed["refs"].is_array(), "{out}");
    }
    let followed = s.told(&["rev-parse", "--abbrev-ref", "feat@{u}"]);
    assert_eq!(followed, "origin/feat\n");
    let followed = s.told(&["rev-parse", "--abbrev-ref", "main@{u}"]);
    assert_eq!(followed, "origin/main\n");
}

/// A ref refused here fails the push as JSON: one object on stderr, with
/// git's exit code, that holds the refs and why each was refused.
#[test]
fn a_refusal_as_json_is_json_alone_on_each_stream() {
    let s = served();
    ok(alt(&s.pair.alt, &["push", "origin", "main"]));
    let out = crate::alt_command()
        .current_dir(&s.pair.alt)
        .env("ALT_NO_DAEMON", "1")
        .args(["push", "origin", "f2:main", "feat", "--json"])
        .output()
        .unwrap();
    let (stdout, stderr) = (&out.stdout, &out.stderr);
    let said = String::from_utf8_lossy(stderr);
    assert_eq!(out.status.code(), Some(1), "{said}");
    // a failure as JSON is all on stderr, what was said of the refs in it
    assert!(stdout.is_empty(), "{}", String::from_utf8_lossy(stdout));
    let error: alt_json::Value =
        alt_json::from_slice(stderr).unwrap_or_else(|e| panic!("{e}: {said}"));
    assert_eq!(error["error"]["kind"], "precondition_failed", "{said}");
    let told = error["error"]["details"]["command_output"]["text"].as_str();
    let parsed: alt_json::Value = alt_json::from_str(told.unwrap()).unwrap();
    let refs = parsed["refs"].as_array().unwrap();
    let main = refs
        .iter()
        .find(|r| r["name"] == "refs/heads/main")
        .unwrap();
    assert_eq!(main["status"], "rejected");
    assert_eq!(main["reason"], "non-fast-forward");
    let feat = refs
        .iter()
        .find(|r| r["name"] == "refs/heads/feat")
        .unwrap();
    assert_eq!(feat["status"], "ok");
    assert_eq!(said.lines().count(), 1, "{said}");
}

/// `push -u` writes the configuration, so a principal that may not write
/// is refused the push as any command that writes is, before it says or
/// writes anything, even where the remote has every ref already.
#[test]
fn push_u_of_what_the_remote_has_is_refused_to_a_principal_that_may_not_write() {
    let s = served();
    // the remote-tracking ref already where the remote has it, so no ref moves
    s.told(&["push", "origin", "main"]);
    std::fs::write(s.pair.alt.join(".alt/policy"), "agent:alice -> read-only\n").unwrap();
    let out = crate::alt_command()
        .current_dir(&s.pair.alt)
        .env("ALT_NO_DAEMON", "1")
        .env("ALT_PRINCIPAL_ID", "alice")
        .env("ALT_PRINCIPAL_KIND", "agent")
        .args(["push", "-u", "origin", "main"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{said}");
    let refused = "fatal: capability denied: principal cannot write (read-only)\n";
    assert!(said.starts_with(refused), "{said}");
    assert!(!said.contains("up-to-date"), "{said}");
    let shown = String::from_utf8_lossy(&out.stdout);
    assert!(shown.is_empty(), "{shown}");
    std::fs::remove_file(s.pair.alt.join(".alt/policy")).unwrap();
    let listed = s.told(&["config", "--list"]);
    assert!(!listed.contains("branch.main.merge"), "{listed}");
}
