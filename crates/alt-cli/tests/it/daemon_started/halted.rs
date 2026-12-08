//! The wait for a daemon that was told to stop.

use std::sync::mpsc::{TryRecvError, channel};

use alt_cli::daemon_meta::{Halted, halt};

use super::mute::listening;
use super::*;

/// The wait for a daemon that was told to stop is over when the daemon
/// is, and at nothing else. Given an hour, it goes on while the daemon,
/// which heeds no signal to stop, is there, and it ends as the daemon
/// does: a wait that went on to the hour is not heard of in the minute
/// it is given here once the daemon has ended.
#[test]
fn the_wait_for_a_daemon_told_to_stop_ends_with_the_daemon_and_with_nothing_else() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    // told to stop, it says that it was and goes on
    let heeds_none = "signal.signal(signal.SIGTERM, lambda *told: open(sys.argv[1] + '.told', \
                      'w').close())\n\
                      open(sys.argv[1] + '.armed', 'w').close()\n\
                      while True:\n    time.sleep(600)";
    let mut daemon = listening(&dir, &sock, heeds_none);
    wait_for(&sock.with_extension("sock.armed"));
    let named = daemon.id();
    let (said, heard) = channel();
    let at = sock.clone();
    let hour = Duration::from_secs(3600);
    let waits = std::thread::spawn(move || said.send(halt(&at, named, hour)).unwrap());
    // the daemon has been told and is there: the wait goes on
    wait_for(&sock.with_extension("sock.told"));
    assert_eq!(heard.try_recv(), Err(TryRecvError::Empty));
    // it ends, and is gone once the process that started it has asked
    daemon.kill().unwrap();
    daemon.wait().unwrap();
    let ended = heard.recv_timeout(Duration::from_secs(60));
    assert_eq!(ended, Ok(Halted::Stopped));
    waits.join().unwrap();
    dir.ended();
}

/// The process noted in the scene, the one test-made process that notes
/// itself.
pub(super) fn noted(dir: &Scene) -> u32 {
    let notes = std::fs::read_to_string(dir.notes()).unwrap();
    notes.lines().next().unwrap().parse().unwrap()
}

/// A daemon that discards SIGTERM goes on as though it was not sent: it
/// is not waited for, whatever time there is.
#[test]
fn a_daemon_that_discards_the_signal_to_stop_is_not_waited_for() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let discards = "signal.signal(signal.SIGTERM, signal.SIG_IGN)\n\
                    open(sys.argv[1] + '.armed', 'w').close()\n\
                    time.sleep(600)";
    let mut daemon = listening(&dir, &sock, discards);
    wait_for(&sock.with_extension("sock.armed"));
    let (named, at) = (daemon.id(), sock.clone());
    let (said, heard) = channel();
    let hour = Duration::from_secs(3600);
    std::thread::spawn(move || said.send(halt(&at, named, hour)));
    assert_eq!(
        heard.recv_timeout(Duration::from_secs(60)),
        Ok(Halted::Stays)
    );
    assert!(daemon.try_wait().unwrap().is_none());
    daemon.kill().unwrap();
    daemon.wait().unwrap();
    dir.ended();
}

/// A daemon that takes longer to end than the clock once gave it, as one
/// given little of the processor does, is waited for until it has:
/// `stop` finds it stopped, not going on.
#[test]
fn a_daemon_long_in_ending_is_waited_for_until_it_has() {
    let dir = Scene::new();
    let alt_dir = dir.path();
    let sock = alt_dir.join("daemon.sock");
    let slow = "def ending(*told):\n\
                \x20   time.sleep(6)\n\
                \x20   os._exit(0)\n\
                signal.signal(signal.SIGTERM, ending)\n\
                open(sys.argv[1] + '.armed', 'w').close()\n\
                time.sleep(600)";
    let mut daemon = listening(&dir, &sock, slow);
    wait_for(&sock.with_extension("sock.armed"));
    let meta = format!("{}\n/another/altd\n1\n1\n\n\n", daemon.id());
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    let began = Instant::now();
    assert_eq!(alt_cli::daemon_meta::stop(alt_dir), Ok(()));
    assert!(began.elapsed() >= Duration::from_secs(6));
    assert!(daemon.wait().unwrap().success());
    dir.ended();
}

/// What a daemon listened with, held by a child of its own that takes no
/// connection from it and never lets go: once there is no more time, the
/// wait says which process holds it.
#[test]
fn what_a_stopped_daemon_listened_with_is_said_to_be_held_by_the_process_that_holds_it() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let holds = "if os.fork() == 0:\n\
                 \x20   note()\n\
                 \x20   open(sys.argv[1] + '.held', 'w').close()\n\
                 \x20   time.sleep(600)\n\
                 time.sleep(600)";
    let mut daemon = listening(&dir, &sock, holds);
    wait_for(&sock.with_extension("sock.held"));
    let holder = noted(&dir);
    let held = halt(&sock, daemon.id(), Duration::from_secs(2));
    assert_eq!(held, Halted::Lingers(vec![holder]));
    assert!(!daemon.wait().unwrap().success());
    alt_os::sys::kill(holder as i32, alt_os::sys::SIGKILL).unwrap();
    dir.ended();
}
