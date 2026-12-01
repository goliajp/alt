//! A daemon that was stopped to make way leaves, for a moment, a queue
//! that still takes a connection and then hangs up on it. That is
//! nobody answering: the command goes on waiting for the daemon it
//! started, and does not take the place for held by another.

use super::mute::listening;
use super::*;

/// A process listens and answers nothing, and what it listens with is
/// held a moment longer by a child of its own once it has ended.
const HELD_ON: &str = "import os\n\
                       if os.fork() == 0:\n    \
                           parent = os.getppid()\n    \
                           while os.getppid() == parent: time.sleep(0.005)\n    \
                           time.sleep(0.3)\n    \
                           os._exit(0)\n\
                       time.sleep(600)";

/// An `altd` that is slow to come to anything, leaves a line once it
/// has, and cannot start.
const SLOW: &str = "sleep 2\necho started >> \"$1/starts\"\nexit 1";

#[test]
fn a_queue_the_daemon_that_was_stopped_left_is_not_taken_for_another_that_answers() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(dir.path(), SLOW);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut stuck = listening(&alt_dir.join("daemon.sock"), HELD_ON);
    let declared =
        declared(&bin).replacen(&std::process::id().to_string(), &stuck.id().to_string(), 1);
    std::fs::write(alt_dir.join("daemon.meta"), declared).unwrap();
    let ended = std::thread::spawn(move || stuck.wait().unwrap());
    let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    let told = String::from_utf8_lossy(&said.stderr).into_owned();
    assert!(
        told.contains("was stopped, and no other could be started"),
        "{told}"
    );
    assert!(!ended.join().unwrap().success());
    // the daemon started in its place was waited for, to the end it came to
    let started = std::fs::read_to_string(alt_dir.join("starts"));
    assert_eq!(started.ok().as_deref(), Some("started\n"), "{told}");
}
