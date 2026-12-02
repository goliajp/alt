//! A daemon that was stopped to make way may leave, for a moment, a
//! queue that still takes a connection and then hangs up on it. The
//! wait for the daemon to stop goes on until that queue is gone too: a
//! daemon started before would take it for one that runs and not start,
//! a command for one that answers in its place, and `stop` for another
//! daemon.

use super::mute::listening;
use super::*;

/// A process listens and answers nothing, and what it listens with is
/// held on by a child of its own once it has ended: the child takes
/// whatever connection waits by then, and lets go once two more were
/// taken into its queue, then leaves a mark that it has. It holds on for
/// a minute at most.
const HELD_ON: &str = "import os\n\
                       if os.fork() == 0:\n\
                       \x20   parent = os.getppid()\n\
                       \x20   while os.getppid() == parent: time.sleep(0.005)\n\
                       \x20   s.setblocking(False)\n\
                       \x20   try:\n\
                       \x20       while True: s.accept()[0].close()\n\
                       \x20   except BlockingIOError: pass\n\
                       \x20   asked, until = 0, time.time() + 60\n\
                       \x20   while asked < 2 and time.time() < until:\n\
                       \x20       try:\n\
                       \x20           s.accept()[0].close()\n\
                       \x20           asked += 1\n\
                       \x20       except BlockingIOError: time.sleep(0.005)\n\
                       \x20   s.close()\n\
                       \x20   open(sys.argv[1] + '.let', 'w').close()\n\
                       \x20   os._exit(0)\n\
                       time.sleep(600)";

/// A process listens and answers nothing, and what it listens with is
/// held a moment longer by a child of its own once it has ended.
const HELD_A_MOMENT: &str = "import os\n\
                             if os.fork() == 0:\n    \
                                 parent = os.getppid()\n    \
                                 while os.getppid() == parent: time.sleep(0.005)\n    \
                                 time.sleep(0.3)\n    \
                                 os._exit(0)\n\
                             time.sleep(600)";

/// An `altd` that is slow to come to anything, leaves a line once it
/// has, and cannot start.
const SLOW: &str = "sleep 2\necho started >> \"$1/starts\"\nexit 1";

/// The meta of a daemon of `bin` whose process is `daemon`.
fn named(bin: &Path, daemon: u32) -> String {
    declared(bin).replacen(&std::process::id().to_string(), &daemon.to_string(), 1)
}

#[test]
fn a_queue_the_daemon_that_was_stopped_left_is_not_taken_for_another_that_answers() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(dir.path(), SLOW);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut stuck = listening(&alt_dir.join("daemon.sock"), HELD_A_MOMENT);
    std::fs::write(alt_dir.join("daemon.meta"), named(&bin, stuck.id())).unwrap();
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

/// This build's `altd`, started in the place of one that was stopped,
/// is not kept out by the queue that one left: it starts, and serves
/// the command that started it and the next.
#[test]
fn the_daemon_started_in_the_place_of_one_stopped_listens_once_its_queue_is_gone() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    for program in [env!("CARGO_BIN_EXE_alt"), env!("CARGO_BIN_EXE_altd")] {
        let program = Path::new(program);
        crate::copy_program(program, &bin.join(program.file_name().unwrap()));
    }
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut stuck = listening(&alt_dir.join("daemon.sock"), HELD_ON);
    std::fs::write(alt_dir.join("daemon.meta"), named(&bin, stuck.id())).unwrap();
    let stopped = stuck.id();
    let started = format!("process {stopped} was stopped and another started\n");
    let ended = std::thread::spawn(move || stuck.wait().unwrap());
    let run = || {
        let mut command = crate::alt_at(bin.join("alt"));
        command.current_dir(&root).env_remove("LOCPATH");
        command.env("ALT_DAEMON_IDLE_MS", "2000");
        command.args(["rev-parse", "HEAD"]).output().unwrap()
    };
    let said = run();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    let told = String::from_utf8_lossy(&said.stderr).into_owned();
    assert!(told.contains(&started), "{told}");
    assert!(!ended.join().unwrap().success());
    assert!(alt_dir.join("daemon.sock.let").exists());
    // the daemon that was started answers the next command as its own
    let again = run();
    assert_eq!(String::from_utf8_lossy(&again.stdout), head);
    assert_eq!(String::from_utf8_lossy(&again.stderr), "");
    let serving = alt_cli::daemon_meta::process(&alt_dir).unwrap();
    assert_ne!(serving, stopped);
}

/// A daemon that is stopped for the store to change under it leaves the
/// same queue: `stop` waits for that, and does not take it for another
/// daemon that answers in its place.
#[test]
fn a_queue_the_daemon_that_was_stopped_left_is_not_taken_for_another_daemon_by_stop() {
    let dir = alt_os::temp::tempdir().unwrap();
    let alt_dir = dir.path();
    let mut stuck = listening(&alt_dir.join("daemon.sock"), HELD_ON);
    let meta = format!("{}\n/another/altd\n1\n1\n\n\n", stuck.id());
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    let ended = std::thread::spawn(move || stuck.wait().unwrap());
    assert_eq!(alt_cli::daemon_meta::stop(alt_dir), Ok(()));
    assert!(!ended.join().unwrap().success());
    assert!(alt_dir.join("daemon.sock.let").exists());
}
