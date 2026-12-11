//! A repository moved while its daemon runs: the daemon's socket goes
//! along, but the daemon serves the path the repository was at. A client
//! gives it no request, and the daemon of the place the repository is at
//! now serves it; one put at the old place gets one of its own.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Output;
use std::time::Duration;

use alt_cli::daemon::{read_frame, write_frame};
use alt_cli::daemon_meta::HELLO;

/// `alt` in `cwd` through the daemon, which stays for a minute.
fn alt(cwd: &Path, args: &[&str]) -> Output {
    crate::alt_command()
        .current_dir(cwd)
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .env("ALT_DAEMON_IDLE_MS", "60000")
        .args(args)
        .output()
        .unwrap()
}

fn ok(o: Output) -> String {
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "stderr: {said}");
    String::from_utf8(o.stdout).unwrap()
}

/// The daemon `daemon.meta` under `root` names.
fn daemon_of(root: &Path) -> u32 {
    let meta = std::fs::read_to_string(root.join(".alt/daemon.meta")).unwrap();
    meta.lines().next().unwrap().parse().unwrap()
}

#[test]
fn a_moved_repository_is_served_by_a_daemon_where_it_is_now() {
    let scene = crate::scene::Scene::new();
    let (one, two) = (scene.path().join("one"), scene.path().join("two"));
    std::fs::create_dir(&one).unwrap();
    ok(alt(&one, &["init", "."]));
    std::fs::write(one.join("a"), "a\n").unwrap();
    ok(alt(&one, &["add", "a"]));
    ok(alt(&one, &["commit", "-m", "first"]));
    let first = daemon_of(&one);

    std::fs::rename(&one, &two).unwrap();
    std::fs::write(two.join("b"), "b\n").unwrap();
    ok(alt(&two, &["add", "b"]));
    ok(alt(&two, &["commit", "-m", "second"]));
    let status = ok(alt(&two, &["status", "--porcelain"]));
    assert_eq!(status, "");
    let log = ok(alt(&two, &["log", "--format=%s"]));
    assert_eq!(log, "second\nfirst\n");
    let now = daemon_of(&two);
    assert_ne!(now, first);
    let gone = crate::scene::ended_within(first, Duration::from_secs(10));
    assert!(gone, "the daemon {first} of the place left serves on");

    // another repository where the first one was is served on its own
    std::fs::create_dir(&one).unwrap();
    ok(alt(&one, &["init", "."]));
    std::fs::write(one.join("c"), "c\n").unwrap();
    ok(alt(&one, &["add", "c"]));
    ok(alt(&one, &["commit", "-m", "other"]));
    assert_eq!(ok(alt(&one, &["log", "--format=%s"])), "other\n");
    assert_eq!(ok(alt(&two, &["log", "--format=%s"])), "second\nfirst\n");
    assert_ne!(daemon_of(&one), now);
    assert_eq!(daemon_of(&two), now);
}

/// A daemon whose repository was moved ends at the next connection made to
/// it, as by a client that did not read `daemon.meta` first, and answers
/// nothing on it. The next command is served by a daemon of its own and
/// says nothing of the one that ended.
#[test]
fn a_daemon_whose_repository_moved_ends_at_the_next_connection() {
    let scene = crate::scene::Scene::new();
    let (one, two) = (scene.path().join("one"), scene.path().join("two"));
    std::fs::create_dir(&one).unwrap();
    ok(alt(&one, &["init", "."]));
    std::fs::write(one.join("a"), "a\n").unwrap();
    ok(alt(&one, &["add", "a"]));
    ok(alt(&one, &["commit", "-m", "first"]));
    let first = daemon_of(&one);

    std::fs::rename(&one, &two).unwrap();
    let mut stream = UnixStream::connect(two.join(".alt/daemon.sock")).unwrap();
    // a daemon that hung up already makes the write fail instead
    let answer = write_frame(&mut stream, HELLO).and_then(|()| read_frame(&mut stream));
    assert!(answer.is_err(), "the daemon of the place left answered");
    let gone = crate::scene::ended_within(first, Duration::from_secs(10));
    assert!(gone, "the daemon {first} of the place left serves on");

    let status = alt(&two, &["status", "--porcelain"]);
    assert_eq!(String::from_utf8_lossy(&status.stderr), "");
    assert_eq!(ok(status), "");
    assert_ne!(daemon_of(&two), first);
}
