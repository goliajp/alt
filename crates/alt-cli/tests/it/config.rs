//! `alt config <key> | --list`: read-only view of the effective git
//! config the alt repo sees (the `<alt-dir>/git-import/config` file,
//! plus its `include` / `includeIf` resolutions).

use std::fs;
use std::path::Path;
use std::process::Output;

fn alt(repo: &Path, args: &[&str]) -> Output {
    crate::alt_command()
        .current_dir(repo)
        .env("ALT_NO_DAEMON", "1")
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .args(args)
        .output()
        .unwrap()
}

fn ok(o: Output) -> String {
    assert!(
        o.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

fn setup(tmp: &Path) {
    ok(alt(tmp, &["init"]));
    // Drop a hand-written config into the alt store; the on-disk path
    // alt-repo reads is `<alt-dir>/git-import/config`, mirroring the
    // import contract. We bypass `alt config <key> <value>` because
    // write support is out of scope for this commit.
    let dir = tmp.join(".alt").join("git-import");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("config"),
        "[user]\n\tname = Tester\n\temail = test@example.com\n[core]\n\tcustom = yes\n",
    )
    .unwrap();
}

#[test]
fn config_reads_a_single_key() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    let name = ok(alt(tmp.path(), &["config", "user.name"]));
    assert_eq!(name.trim(), "Tester");
    let email = ok(alt(tmp.path(), &["config", "user.email"]));
    assert_eq!(email.trim(), "test@example.com");
}

#[test]
fn config_missing_key_fails() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    // as git's: 1 and nothing said, with --get as without
    for args in [
        &["config", "nope.key"][..],
        &["config", "--get", "nope.key"],
    ] {
        let out = alt(tmp.path(), args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            out.stdout.is_empty() && out.stderr.is_empty(),
            "{args:?}: {out:?}"
        );
    }
    assert_eq!(
        ok(alt(tmp.path(), &["config", "--get", "user.name"])),
        "Tester\n"
    );
}

#[test]
fn config_list_emits_every_entry() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    let out = ok(alt(tmp.path(), &["config", "--list"]));
    // expect every key in alphabetical-by-file order (file order, not
    // sorted — the implementation walks `cfg.entries`)
    assert!(out.contains("user.name=Tester"), "got: {out}");
    assert!(out.contains("user.email=test@example.com"), "got: {out}");
    assert!(out.contains("core.custom=yes"), "got: {out}");
}

#[test]
fn config_set_then_read_round_trips() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    ok(alt(tmp.path(), &["config", "user.name", "Alice"]));
    let read = ok(alt(tmp.path(), &["config", "user.name"]));
    assert_eq!(read.trim(), "Alice");
}

#[test]
fn config_set_overwrites_existing_value() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    // setup() writes user.name = Tester
    ok(alt(tmp.path(), &["config", "user.name", "Bob"]));
    let read = ok(alt(tmp.path(), &["config", "user.name"]));
    assert_eq!(read.trim(), "Bob");
}

#[test]
fn config_unset_removes_the_key() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    ok(alt(tmp.path(), &["config", "--unset", "user.name"]));
    let out = alt(tmp.path(), &["config", "user.name"]);
    assert!(!out.status.success());
}

#[test]
fn config_unset_missing_key_fails() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    // as git's: 5 and nothing said
    let out = alt(tmp.path(), &["config", "--unset", "nope.key"]);
    assert_eq!(out.status.code(), Some(5));
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
}

#[test]
fn config_set_creates_file_if_missing() {
    let tmp = alt_os::temp::tempdir().unwrap();
    ok(alt(tmp.path(), &["init"]));
    // No git-import/config has been written by setup() here.
    ok(alt(
        tmp.path(),
        &["config", "user.email", "alice@example.com"],
    ));
    let read = ok(alt(tmp.path(), &["config", "user.email"]));
    assert_eq!(read.trim(), "alice@example.com");
}

#[test]
fn config_rejects_malformed_dotted_key() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    let out = alt(tmp.path(), &["config", "user"]); // no dot
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("bad config key"), "got: {err}");
}

/// The URLs and refspecs of a remote read as git's `remote.<name>.*`
/// variables, one by one and in the list, beside git.
#[test]
fn a_remote_is_read_as_the_variables_git_keeps_it_as() {
    use crate::like_git::{Pair, alt, git};
    let pair = Pair::new();
    pair.both(&["remote", "add", "origin", "https://example.invalid/o.git"]);
    let pushed = ["remote", "set-url", "--add", "--push", "origin"];
    pair.both(&[&pushed[..], &["https://example.invalid/p.git"]].concat());
    let read = |at: &Path, run: fn(&Path, &[&str]) -> Output| {
        let mut said: Vec<String> = [
            &["config", "--get", "remote.origin.url"][..],
            &["config", "remote.origin.fetch"],
            &["config", "--get", "remote.origin.pushurl"],
            &["config", "--get", "remote.Origin.url"],
        ]
        .iter()
        .map(|args| {
            let o = run(at, args);
            format!(
                "{:?} {}",
                o.status.code(),
                String::from_utf8_lossy(&o.stdout)
            )
        })
        .collect();
        let listed = ok(run(at, &["config", "--list"]));
        said.extend(
            listed
                .lines()
                .filter(|l| l.starts_with("remote."))
                .map(str::to_owned),
        );
        said
    };
    let given = read(&pair.git, git);
    assert_eq!(read(&pair.alt, alt), given);
    assert_eq!(given[0], "Some(0) https://example.invalid/o.git\n");
}

#[test]
fn the_subcommands_of_git_set_get_unset_and_list() {
    let tmp = alt_os::temp::tempdir().unwrap();
    setup(tmp.path());
    let at = tmp.path();
    ok(alt(
        at,
        &["config", "set", "advice.addIgnoredFile", "false"],
    ));
    let read = ok(alt(at, &["config", "get", "advice.addIgnoredFile"]));
    assert_eq!(read, "false\n");
    assert!(ok(alt(at, &["config", "list"])).contains("advice.addignoredfile=false\n"));
    ok(alt(at, &["config", "unset", "advice.addIgnoredFile"]));
    assert!(
        !alt(at, &["config", "get", "advice.addIgnoredFile"])
            .status
            .success()
    );
    for wrong in [
        &["set", "user.name"][..],
        &["get"],
        &["list", "x"],
        &["a.b", "c", "d"],
    ] {
        let out = alt(at, &[&["config"][..], wrong].concat());
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("usage: alt config"), "{wrong:?}: {err}");
    }
}
