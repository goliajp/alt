//! `alt push --dry-run` beside git's, both asking one server: what each
//! says it would push, and that nothing moves on the server or here.

use std::path::Path;
use std::process::Output;

use crate::like_git::{Pair, alt, ok};
use crate::wire_test_server;

/// The refs of the bare repository at `dir`.
fn refs_at(dir: &Path) -> String {
    let listed = alt_testutil::git_command()
        .current_dir(dir)
        .args(["for-each-ref", "--format=%(refname) %(objectname)"])
        .output()
        .unwrap();
    ok(listed)
}

fn said(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// The same dry run in both ends with `code` and says the same
/// `lines` first on stderr; what alt said.
fn same_dry_run(pair: &Pair, args: &[&str], code: i32, lines: usize) -> String {
    let (a, g) = pair.run(args);
    assert_eq!(a.status.code(), Some(code), "{args:?}: {}", said(&a));
    assert_eq!(g.status.code(), Some(code), "{args:?}: {}", said(&g));
    let first = |text: String| text.lines().take(lines).collect::<Vec<_>>().join("\n");
    assert_eq!(first(said(&a)), first(said(&g)), "{args:?}");
    assert!(a.stdout.is_empty() && g.stdout.is_empty(), "{args:?}");
    said(&a)
}

#[test]
fn a_dry_run_says_what_git_says_and_moves_nothing() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    pair.write("a", "a\nb\n");
    pair.commit_all_at("second", 1_700_000_002);
    let trees = alt_os::temp::tempdir().unwrap();
    let server = trees.path().join("server.git");
    let made = alt_testutil::git_command()
        .args(["clone", "-q", "--bare"])
        .arg(&pair.git)
        .arg(&server)
        .output()
        .unwrap();
    ok(made);
    let url = wire_test_server::spawn(server.clone());
    pair.both(&["remote", "add", "origin", &url]);
    let held = refs_at(&server);

    let told = same_dry_run(&pair, &["push", "--dry-run", "origin", "main"], 0, 1);
    assert_eq!(told, "Everything up-to-date\n");
    pair.write("a", "a\nb\nc\n");
    pair.commit_all_at("third", 1_700_000_003);
    let told = same_dry_run(&pair, &["push", "-n", "origin", "main"], 0, 2);
    assert!(
        told.contains("..") && told.ends_with("  main -> main\n"),
        "{told}"
    );
    let told = same_dry_run(&pair, &["push", "-n", "origin", "main:other"], 0, 2);
    assert!(
        told.contains(" * [new branch]      main -> other\n"),
        "{told}"
    );
    same_dry_run(&pair, &["push", "-n", "origin", "main", "main:other"], 0, 3);
    pair.both(&["branch", "old", "main~2"]);
    let told = same_dry_run(&pair, &["push", "-n", "origin", "old:main"], 1, 3);
    assert!(told.contains("! [rejected]        old -> main (non-fast-forward)"));
    let told = same_dry_run(&pair, &["push", "-n", "-f", "origin", "old:main"], 0, 2);
    assert!(told.ends_with(" old -> main (forced update)\n"), "{told}");
    same_dry_run(&pair, &["push", "-n", "origin", "+old:main"], 0, 2);

    let json = ok(alt(&pair.alt, &["push", "-n", "origin", "main", "--json"]));
    assert!(json.contains("\"dry_run\":true"), "{json}");
    assert!(json.contains("\"status\":\"fast-forward\""), "{json}");
    assert_eq!(refs_at(&server), held);
    // no ref of the remote is noted here for what was not pushed
    let listed = ok(alt(&pair.alt, &["for-each-ref"]));
    assert!(!listed.contains("refs/remotes/"), "{listed}");
}

/// A dry run is held to the local policy as a push is: what the
/// principal may not push, a dry run refuses, and says nothing of it.
#[test]
fn a_dry_run_refuses_what_the_local_policy_refuses() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    pair.write("a", "a\nb\n");
    pair.commit_all_at("second", 1_700_000_002);
    let trees = alt_os::temp::tempdir().unwrap();
    let server = trees.path().join("server.git");
    let made = alt_testutil::git_command()
        .args(["clone", "-q", "--bare"])
        .arg(&pair.git)
        .arg(&server)
        .output()
        .unwrap();
    ok(made);
    let url = wire_test_server::spawn(server.clone());
    ok(alt(&pair.alt, &["remote", "add", "origin", &url]));
    // the server has the second, here the third: main moves on, old back
    pair.write("a", "a\nb\nc\n");
    pair.commit_all_at("third", 1_700_000_003);
    ok(alt(&pair.alt, &["branch", "old", "main~2"]));
    let as_alice = |args: &[&str]| {
        crate::alt_command()
            .current_dir(&pair.alt)
            .env("ALT_NO_DAEMON", "1")
            .env("ALT_PRINCIPAL_ID", "alice")
            .env("ALT_PRINCIPAL_KIND", "agent")
            .args(args)
            .output()
            .unwrap()
    };
    // with no policy the dry runs go through
    for args in [
        &["push", "-n", "origin", "main"][..],
        &["push", "-n", "-f", "origin", "old:main"],
    ] {
        ok(as_alice(args));
    }
    let policy = pair.alt.join(".alt/policy");
    for (rule, args, why) in [
        (
            "read-only",
            &["push", "-n", "origin", "main"][..],
            "(read-only)",
        ),
        (
            "branch=feature/*",
            &["push", "-n", "origin", "main"],
            "branch_allow",
        ),
        (
            "forbid-force",
            &["push", "-n", "-f", "origin", "old:main"],
            "forbid_force",
        ),
    ] {
        std::fs::write(&policy, format!("agent:alice -> {rule}\n")).unwrap();
        let out = as_alice(args);
        assert_eq!(out.status.code(), Some(1), "{rule}: {}", said(&out));
        assert!(out.stdout.is_empty(), "{rule}");
        let told = said(&out);
        assert!(
            told.contains(why) && !told.contains("To "),
            "{rule}: {told}"
        );
    }
    std::fs::remove_file(&policy).unwrap();
}

/// A dry run only reads: it says what a push would do while a command
/// that writes holds the workspace, and waits for nothing.
#[test]
fn a_dry_run_says_its_say_while_a_writer_holds_the_workspace() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    let trees = alt_os::temp::tempdir().unwrap();
    let server = trees.path().join("server.git");
    let made = alt_testutil::git_command()
        .args(["clone", "-q", "--bare"])
        .arg(&pair.git)
        .arg(&server)
        .output()
        .unwrap();
    ok(made);
    let url = wire_test_server::spawn(server);
    ok(alt(&pair.alt, &["remote", "add", "origin", &url]));
    pair.write("a", "a\nb\n");
    pair.commit_all_at("second", 1_700_000_002);
    let mut lock = std::fs::File::options();
    let lock = lock.read(true).write(true).create(true).truncate(false);
    let lock = lock.open(pair.alt.join(".alt/write.lock")).unwrap();
    assert!(alt_os::lock::try_acquire(&lock, alt_os::lock::Mode::Exclusive).unwrap());
    let mut run = crate::alt_command();
    run.current_dir(&pair.alt).env("ALT_NO_DAEMON", "1");
    run.args(["push", "-n", "origin", "main"]);
    let mut running = run.stderr(alt_os::process::Stdio::piped()).spawn().unwrap();
    let start = std::time::Instant::now();
    while running.try_wait().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(30) {
            running.kill().unwrap();
            panic!("the dry run waited for the writer");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let ran = running.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&ran.stderr).into_owned();
    assert!(ran.status.success(), "{said}");
    assert!(said.ends_with("  main -> main\n"), "{said}");
    drop(lock);
}
