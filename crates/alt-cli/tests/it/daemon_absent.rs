//! A daemon that cannot start is not waited for: the command runs itself
//! at once. The wait for one that is starting is five seconds long.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::like_git::{alt, alt_daemon, ok};

/// The least a command that waits for a daemon does not come to waits.
const WAIT: Duration = Duration::from_secs(5);

fn repo(root: &Path) -> String {
    std::fs::create_dir_all(root).unwrap();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("a"), "a\n").unwrap();
    ok(alt(root, &["add", "a"]));
    ok(alt(root, &["commit", "-m", "c1"]));
    ok(alt(root, &["rev-parse", "HEAD"]))
}

#[test]
fn a_daemon_that_exits_as_it_starts_is_not_waited_for() {
    let dir = crate::scene::Scene::new();
    let root = dir.path().join("r");
    let head = repo(&root);
    // a directory where the socket goes: nothing can listen there
    std::fs::create_dir(root.join(".alt/daemon.sock")).unwrap();
    let timed = |args: &[&str]| {
        let started = Instant::now();
        let said = ok(alt_daemon(&root, args));
        (said, started.elapsed())
    };
    assert!(crate::does_not_wait(WAIT, || {
        let (said, took) = timed(&["rev-parse", "HEAD"]);
        assert_eq!(said, head);
        took
    }));
    let mut made = 1;
    assert!(crate::does_not_wait(WAIT, || {
        made += 1;
        std::fs::write(root.join("b"), format!("{made}\n")).unwrap();
        timed(&["add", "b"]).1
    }));
    let mut commits = 1;
    assert!(crate::does_not_wait(WAIT, || {
        commits += 1;
        std::fs::write(root.join("b"), format!("commit {commits}\n")).unwrap();
        ok(alt(&root, &["add", "b"]));
        timed(&["commit", "-m", "another"]).1
    }));
    let counted = ok(alt(&root, &["rev-list", "--count", "HEAD"]));
    assert_eq!(counted, format!("{commits}\n"));
}
