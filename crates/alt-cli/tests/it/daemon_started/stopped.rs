//! A daemon that SIGTERM ends only later, if at all: one that is stopped,
//! and one that has not taken the SIGTERM it was sent before. One stopped
//! by a signal, and one that cannot take the signal yet, are not waited
//! for, whatever time there is; one stopped by a process that traces it,
//! and one that takes the signal it was sent a moment ago, are.

use std::sync::mpsc::channel;

use alt_cli::daemon_meta::{Halted, halt};

use super::mute::listening;
use super::*;

/// What `halt` comes to for the daemon `named` at `sock`, given an hour:
/// none where it comes to nothing within a minute.
fn halted_within_a_minute(sock: &Path, named: u32) -> Option<Halted> {
    let (said, heard) = channel();
    let at = sock.to_owned();
    std::thread::spawn(move || said.send(halt(&at, named, Duration::from_secs(3600))));
    heard.recv_timeout(Duration::from_secs(60)).ok()
}

/// What `halt` comes to for a daemon that runs `then` and is stopped by
/// SIGSTOP once it is ready.
fn halted_once_stopped(then: &str) -> Option<Halted> {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let daemon = listening(&dir, &sock, then);
    wait_for(&sock.with_extension("sock.armed"));
    let named = daemon.id();
    alt_os::sys::kill(named as i32, alt_os::sys::SIGSTOP).unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while !alt_os::process::suspended(named) {
        assert!(Instant::now() < until, "it was never stopped");
        std::thread::sleep(Duration::from_millis(10));
    }
    let halted = halted_within_a_minute(&sock, named);
    drop(daemon);
    dir.ended();
    halted
}

/// A daemon stopped by SIGSTOP that catches SIGTERM is not waited for:
/// it takes the signal once it is continued.
#[test]
fn a_daemon_stopped_by_a_signal_is_not_waited_for() {
    let catches = "signal.signal(signal.SIGTERM, lambda *told: os._exit(0))\n\
                   open(sys.argv[1] + '.armed', 'w').close()\n\
                   time.sleep(600)";
    assert_eq!(halted_once_stopped(catches), Some(Halted::Suspended));
}

/// A daemon stopped by SIGSTOP that leaves SIGTERM to the system, as
/// `altd` does: the kernel of macOS has it run and end as it is sent the
/// signal, and its end is waited for; Linux leaves it stopped, and it is
/// not waited for.
#[test]
fn a_daemon_stopped_by_a_signal_that_ends_it_is_waited_for_where_it_ends_while_stopped() {
    let leaves = "open(sys.argv[1] + '.armed', 'w').close()\n\
                  time.sleep(600)";
    let halted = halted_once_stopped(leaves);
    match cfg!(target_os = "macos") {
        true => assert_eq!(halted, Some(Halted::Stopped)),
        false => assert_eq!(halted, Some(Halted::Suspended)),
    }
}

/// A daemon stopped by a process that traces it, as a debugger stops one
/// at a breakpoint: it is waited for, and is still so when there is no
/// more time. The next command finds the SIGTERM it was sent waiting, and
/// does not wait for it again: it takes none while it is stopped.
#[cfg(target_os = "linux")]
#[test]
fn a_daemon_stopped_by_a_process_that_traces_it_is_waited_for_once() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    // a child of its own traces it, which it lets do so
    let traced = "import ctypes\n\
                  libc = ctypes.CDLL(None, use_errno=True)\n\
                  libc.prctl(0x59616d61, ctypes.c_ulong(2 ** 64 - 1), 0, 0, 0)\n\
                  parent = os.getpid()\n\
                  if os.fork() == 0:\n\
                  \x20   note()\n\
                  \x20   attached = libc.ptrace(ctypes.c_long(16), ctypes.c_long(parent), None, None)\n\
                  \x20   open(sys.argv[1] + ('.traced' if attached == 0 else '.refused'), 'w').close()\n\
                  \x20   time.sleep(600)\n\
                  time.sleep(600)";
    let daemon = listening(&dir, &sock, traced);
    let named = daemon.id();
    wait_for(&sock.with_extension("sock.traced"));
    let until = Instant::now() + Duration::from_secs(30);
    while state(named) != 't' {
        assert!(Instant::now() < until, "it was never stopped by its tracer");
        std::thread::sleep(Duration::from_millis(10));
    }
    // the first is waited for as long as there is time: no less
    let began = Instant::now();
    let first = halt(&sock, named, Duration::from_secs(1));
    let waited = began.elapsed();
    let next = halted_within_a_minute(&sock, named);
    // its end is told to the tracer first, which waits for nothing: the
    // tracer goes before anything waits for its end, as it would not
    let tracer = super::halted::noted(&dir);
    alt_os::sys::kill(tracer as i32, alt_os::sys::SIGKILL).unwrap();
    drop(daemon);
    dir.ended();
    assert_eq!(first, Halted::Suspended);
    assert!(waited >= Duration::from_secs(1), "waited {waited:?}");
    assert_eq!(next, Some(Halted::Suspended));
}

/// The state of the process `id` as `/proc` tells it.
#[cfg(target_os = "linux")]
pub(super) fn state(id: u32) -> char {
    let stat = std::fs::read_to_string(format!("/proc/{id}/stat")).unwrap();
    stat.rsplit_once(") ").unwrap().1.chars().next().unwrap()
}

/// A daemon that has not taken the SIGTERM a command sent it, and waited
/// for as long as it could, is not waited for by the next command.
#[cfg(target_os = "linux")]
#[test]
fn a_daemon_that_has_not_taken_the_signal_it_was_sent_is_not_waited_for_again() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let blocks = "signal.pthread_sigmask(signal.SIG_BLOCK, [signal.SIGTERM])\n\
                  open(sys.argv[1] + '.armed', 'w').close()\n\
                  time.sleep(600)";
    let daemon = listening(&dir, &sock, blocks);
    wait_for(&sock.with_extension("sock.armed"));
    let named = daemon.id();
    let first = halt(&sock, named, Duration::from_secs(1));
    assert_eq!(first, Halted::Stays);
    assert!(alt_os::process::pending(named, alt_os::sys::SIGTERM));
    assert_eq!(halted_within_a_minute(&sock, named), Some(Halted::Stays));
    drop(daemon);
    dir.ended();
}
