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
