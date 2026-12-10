//! A daemon that was stopped to make way may leave, for a moment, a
//! queue that still takes a connection and then hangs up on it. The
//! wait for the daemon to stop goes on until that queue is gone too: a
//! daemon started before would take it for one that runs and not start,
//! a command for one that answers in its place, and `stop` for another
//! daemon.

use super::mute::listening;
use super::scene::Kept;
use super::*;

/// A process listens and answers nothing, and what it listens with is
/// held on by a child of its own, which notes itself in the scene and
/// leaves a mark once it is there, once the process has ended. The child
/// is woken by the end of the process, not by looking for it now and
/// then: it takes whatever connection waits by then, and once two more
/// were taken into its queue leaves a mark that it lets go, then does:
/// whoever finds the queue gone finds the mark. It holds on for a minute
/// at most.
const HELD_ON: &str = "gone, there = os.pipe()\n\
                       if os.fork() == 0:\n\
                       \x20   note()\n\
                       \x20   os.close(there)\n\
                       \x20   open(sys.argv[1] + '.held', 'w').close()\n\
                       \x20   os.read(gone, 1)\n\
                       \x20   s.setblocking(False)\n\
                       \x20   try:\n\
                       \x20       while True: s.accept()[0].close()\n\
                       \x20   except BlockingIOError: pass\n\
                       \x20   s.settimeout(60)\n\
                       \x20   try:\n\
                       \x20       for asked in range(2): s.accept()[0].close()\n\
                       \x20   except OSError: pass\n\
                       \x20   open(sys.argv[1] + '.let', 'w').close()\n\
                       \x20   s.close()\n\
                       \x20   os._exit(0)\n\
                       os.close(gone)\n\
                       time.sleep(600)";

/// An `altd` that gives way where something takes a connection at the
/// socket already, as this build's does, and otherwise leaves a line and
/// cannot start: started while the queue of [`HELD_ON`] is there, it
/// leaves none.
const AFTER_THE_QUEUE: &str = "if python3 -c 'import socket, sys; \
                               socket.socket(socket.AF_UNIX).connect(sys.argv[1])' \
                               \"$1/daemon.sock\" 2>/dev/null; then exit 0; fi\n\
                               echo started >> \"$1/starts\"\n\
                               exit 1";

/// The process of [`HELD_ON`] at `sock`, once its child is there: a
/// process stopped before would leave no queue, and a child that asked
/// for its parent after it was gone would never take a connection.
fn held_on(scene: &Scene, sock: &Path) -> Kept {
    let stuck = listening(scene, sock, HELD_ON);
    wait_for(&sock.with_extension("sock.held"));
    stuck
}

/// The meta of a daemon of `bin` serving `alt_dir` whose process is
/// `daemon`.
fn named(bin: &Path, alt_dir: &Path, daemon: u32) -> String {
    declared(bin, alt_dir).replacen(&std::process::id().to_string(), &daemon.to_string(), 1)
}

#[test]
fn a_queue_the_daemon_that_was_stopped_left_is_not_taken_for_another_that_answers() {
    let dir = Scene::new();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(&dir, AFTER_THE_QUEUE);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut stuck = held_on(&dir, &alt_dir.join("daemon.sock"));
    std::fs::write(
        alt_dir.join("daemon.meta"),
        named(&bin, &alt_dir, stuck.id()),
    )
    .unwrap();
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
    dir.ended();
}

/// This build's `altd`, started in the place of one that was stopped,
/// is not kept out by the queue that one left: it starts, and serves
/// the command that started it and the next.
#[test]
fn the_daemon_started_in_the_place_of_one_stopped_listens_once_its_queue_is_gone() {
    let dir = Scene::new();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = real_programs(&dir);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut stuck = held_on(&dir, &alt_dir.join("daemon.sock"));
    std::fs::write(
        alt_dir.join("daemon.meta"),
        named(&bin, &alt_dir, stuck.id()),
    )
    .unwrap();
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
    // it leaves once it is idle
    dir.note(serving);
    dir.ended();
}

/// A daemon that is stopped for the store to change under it leaves the
/// same queue: `stop` waits for that, and does not take it for another
/// daemon that answers in its place.
#[test]
fn a_queue_the_daemon_that_was_stopped_left_is_not_taken_for_another_daemon_by_stop() {
    let dir = Scene::new();
    let alt_dir = dir.path();
    let mut stuck = held_on(&dir, &alt_dir.join("daemon.sock"));
    let meta = format!("{}\n/another/altd\n1\n1\n\n\n", stuck.id());
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    let ended = std::thread::spawn(move || stuck.wait().unwrap());
    assert_eq!(alt_cli::daemon_meta::stop(alt_dir), Ok(()));
    assert!(!ended.join().unwrap().success());
    assert!(alt_dir.join("daemon.sock.let").exists());
    dir.ended();
}

/// The child that holds the queue is given no processor at all for
/// longer than the clock once gave it, as under a heavy load: `stop`
/// waits for the queue to go however long that is, and finds the daemon
/// stopped once the child, continued, lets go.
#[test]
fn a_queue_held_by_a_process_given_no_processor_for_a_while_is_waited_for() {
    let dir = Scene::new();
    let alt_dir = dir.path();
    let mut stuck = held_on(&dir, &alt_dir.join("daemon.sock"));
    let notes = std::fs::read_to_string(dir.notes()).unwrap();
    let holder: i32 = notes.lines().next().unwrap().parse().unwrap();
    let meta = format!("{}\n/another/altd\n1\n1\n\n\n", stuck.id());
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    alt_os::sys::kill(holder, alt_os::sys::SIGSTOP).unwrap();
    let (gone, heard) = std::sync::mpsc::channel();
    let ended = std::thread::spawn(move || {
        let ended = stuck.wait().unwrap();
        gone.send(()).unwrap();
        ended
    });
    // continued six seconds after the process has ended, which is after
    // `stop` began to wait for it: later than the five seconds `stop` was
    // once given, however busy the machine is
    let continued = std::thread::spawn(move || {
        heard.recv().unwrap();
        std::thread::sleep(Duration::from_secs(6));
        alt_os::sys::kill(holder, alt_os::sys::SIGCONT).unwrap();
    });
    assert_eq!(alt_cli::daemon_meta::stop(alt_dir), Ok(()));
    continued.join().unwrap();
    assert!(!ended.join().unwrap().success());
    assert!(alt_dir.join("daemon.sock.let").exists());
    dir.ended();
}
