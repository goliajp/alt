//! What the daemon that was stopped left listening, and what listens in
//! its place: the wait for the one to go ends when another has taken the
//! place, and does not go on past its time for one that keeps hanging up.

use std::os::unix::net::UnixListener;
use std::sync::mpsc::channel;

use alt_cli::daemon_meta::{Halted, halt};

use super::halted::noted;
use super::mute::listening;
use super::*;

/// A process listens, and what it listens with is held on by a child of
/// its own, which leaves a mark once it is there, and another once the
/// process has ended; it lets go then once the test leaves a mark that
/// another listens in the place, a minute at most after.
const UNTIL_ANOTHER: &str = "gone, there = os.pipe()\n\
                             if os.fork() == 0:\n\
                             \x20   note()\n\
                             \x20   os.close(there)\n\
                             \x20   open(sys.argv[1] + '.held', 'w').close()\n\
                             \x20   os.read(gone, 1)\n\
                             \x20   open(sys.argv[1] + '.orphaned', 'w').close()\n\
                             \x20   for i in range(6000):\n\
                             \x20       if os.path.exists(sys.argv[1] + '.another'): break\n\
                             \x20       time.sleep(0.01)\n\
                             \x20   s.close()\n\
                             \x20   os._exit(0)\n\
                             os.close(gone)\n\
                             time.sleep(600)";

/// What `halt` comes to for the process `named` at `sock`, given
/// `within`: none where it comes to nothing within a minute.
fn halted_within_a_minute(sock: &Path, named: u32, within: Duration) -> Option<Halted> {
    let (said, heard) = channel();
    let at = sock.to_owned();
    std::thread::spawn(move || said.send(halt(&at, named, within)));
    heard.recv_timeout(Duration::from_secs(60)).ok()
}

/// A child of the stopped process that takes each connection and hangs
/// up on it at once keeps the wait going no longer than its time.
#[test]
fn a_queue_that_hangs_up_at_once_on_each_connection_is_waited_for_no_longer_than_there_is_time() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let hangs_up = "gone, there = os.pipe()\n\
                    if os.fork() == 0:\n\
                    \x20   note()\n\
                    \x20   os.close(there)\n\
                    \x20   open(sys.argv[1] + '.held', 'w').close()\n\
                    \x20   os.read(gone, 1)\n\
                    \x20   while True: s.accept()[0].close()\n\
                    os.close(gone)\n\
                    time.sleep(600)";
    let mut daemon = listening(&dir, &sock, hangs_up);
    wait_for(&sock.with_extension("sock.held"));
    let holder = noted(&dir);
    let halted = halted_within_a_minute(&sock, daemon.id(), Duration::from_secs(2));
    assert_eq!(halted, Some(Halted::Lingers(vec![holder])));
    assert!(!daemon.wait().unwrap().success());
    alt_os::sys::kill(holder as i32, alt_os::sys::SIGKILL).unwrap();
    dir.ended();
}

/// Has `alt_dir` held by this process as a daemon of this build holds
/// it: the lock beside the socket taken, and a socket bound by the name
/// such a daemon gives it, renamed into place.
fn another_of_this_build(alt_dir: &Path) -> (UnixListener, std::fs::File) {
    let lock = std::fs::File::create(alt_dir.join("daemon.sock.lock")).unwrap();
    alt_os::lock::acquire(&lock, alt_os::lock::Mode::Exclusive).unwrap();
    let made = alt_dir.join(format!("sk.{}", std::process::id() % 10_000_000));
    let listener = UnixListener::bind(&made).unwrap();
    std::fs::rename(&made, alt_dir.join("daemon.sock")).unwrap();
    (listener, lock)
}

unsafe extern "C" {
    fn listen(socket: i32, backlog: i32) -> i32;
}

/// The connections that fill the queue of `listener`, at `sock`, once it
/// is made to hold one.
fn filled(listener: &UnixListener, sock: &Path) -> Vec<UnixStream> {
    use std::os::fd::AsRawFd;
    // SAFETY: listen takes no pointers; it only shortens the queue
    assert_eq!(unsafe { listen(listener.as_raw_fd(), 1) }, 0);
    let mut queued = Vec::new();
    while let Ok(one) = alt_os::socket::connect_at_once(sock) {
        queued.push(one);
        assert!(queued.len() < 64, "the queue took {}", queued.len());
    }
    queued
}

/// Another daemon of this build, whose queue is full, has taken the
/// place of the one stopped once what that one left is let go: the wait
/// ends there, not with the time it had, and it is not said that the one
/// stopped still holds what it listened with.
#[test]
fn a_full_queue_of_another_daemon_that_took_the_place_ends_the_wait() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let mut daemon = listening(&dir, &sock, UNTIL_ANOTHER);
    wait_for(&sock.with_extension("sock.held"));
    let (named, at) = (daemon.id(), sock.clone());
    let (said, heard) = channel();
    std::thread::spawn(move || said.send(halt(&at, named, Duration::from_secs(20))));
    wait_for(&sock.with_extension("sock.orphaned"));
    let (listener, _lock) = another_of_this_build(dir.path());
    let _queued = filled(&listener, &sock);
    std::fs::write(sock.with_extension("sock.another"), "").unwrap();
    let halted = heard.recv_timeout(Duration::from_secs(60));
    assert_eq!(halted, Ok(Halted::Stopped));
    assert!(!daemon.wait().unwrap().success());
    dir.ended();
}

/// Another daemon, of a build that takes no lock and binds its socket
/// where it listens, has taken the place: the wait ends there, and does
/// not wait for that one to hang up.
#[test]
fn another_daemon_of_a_build_that_takes_no_lock_that_took_the_place_ends_the_wait() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let mut daemon = listening(&dir, &sock, UNTIL_ANOTHER);
    wait_for(&sock.with_extension("sock.held"));
    let (named, at) = (daemon.id(), sock.clone());
    let (said, heard) = channel();
    std::thread::spawn(move || said.send(halt(&at, named, Duration::from_secs(20))));
    wait_for(&sock.with_extension("sock.orphaned"));
    std::fs::remove_file(&sock).unwrap();
    let _another = UnixListener::bind(&sock).unwrap();
    std::fs::write(sock.with_extension("sock.another"), "").unwrap();
    let halted = heard.recv_timeout(Duration::from_secs(60));
    assert_eq!(halted, Ok(Halted::Stopped));
    assert!(!daemon.wait().unwrap().success());
    dir.ended();
}
