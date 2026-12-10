//! A daemon that cannot start is not waited for: the command runs itself
//! at once. The wait for one that is starting is five seconds long.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::like_git::{alt, alt_daemon, ok};

/// Well under the wait for a daemon, well over what a command takes.
const AT_ONCE: Duration = Duration::from_millis(2500);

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
    for _ in 0..2 {
        let started = Instant::now();
        assert_eq!(ok(alt_daemon(&root, &["rev-parse", "HEAD"])), head);
        let took = started.elapsed();
        assert!(took < AT_ONCE, "took {took:?}");
    }
    let started = Instant::now();
    std::fs::write(root.join("b"), "b\n").unwrap();
    ok(alt_daemon(&root, &["add", "b"]));
    ok(alt_daemon(&root, &["commit", "-m", "c2"]));
    assert!(started.elapsed() < AT_ONCE * 2, "{:?}", started.elapsed());
    assert_eq!(ok(alt(&root, &["rev-list", "--count", "HEAD"])), "2\n");
}
