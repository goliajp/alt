//! The end of a process as the system tells of it, the signals a process
//! discards, and the processes that hold a socket that listens.

use alt_os::process::{self, Exit};
use alt_os::process::{Command, Stdio};
use alt_os::sys;
use std::os::unix::net::UnixListener;
use std::time::Duration;

fn the_end_of_a_process_is_told_of_and_nothing_before_it() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .env(crate::CHILD, "sleep")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let exit = Exit::watch(child.id()).unwrap().expect("it runs");
    assert!(!exit.wait(Duration::from_millis(200)).unwrap());
    assert!(process::kill(child.id()).unwrap());
    assert!(exit.wait(Duration::from_secs(60)).unwrap());
    // ended and not asked about, it discards nothing it was sent before,
    // though the kernel has it discard every signal now
    assert!(!process::ignores(child.id(), sys::SIGTERM));
    // ended and not asked about yet, it is nothing to watch
    assert!(Exit::watch(child.id()).unwrap().is_none());
    child.wait().unwrap();
    assert!(Exit::watch(child.id()).unwrap().is_none());
    assert!(Exit::watch(0x7fff_fff0).unwrap().is_none());
}

fn a_wait_for_a_process_lasts_as_long_as_it_is_asked_to() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .env(crate::CHILD, "sleep")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let exit = Exit::watch(child.id()).unwrap().expect("it runs");
    // a time that is not a whole number of milliseconds
    let within = Duration::from_micros(200_900);
    let began = std::time::Instant::now();
    assert!(!exit.wait(within).unwrap());
    let waited = began.elapsed();
    assert!(process::kill(child.id()).unwrap());
    child.wait().unwrap();
    assert!(waited >= within, "waited {waited:?}");
}

fn a_signal_a_process_discards_is_told_from_one_it_does_not() {
    let this = std::process::id();
    assert!(!process::ignores(this, sys::SIGPIPE));
    sys::ignore_signal(sys::SIGPIPE);
    assert!(process::ignores(this, sys::SIGPIPE));
    assert!(!process::ignores(this, sys::SIGTERM));
    assert!(!process::ignores(0x7fff_fff0, sys::SIGPIPE));
}

fn the_process_that_holds_a_socket_that_listens_is_found_by_where_it_was_bound() {
    use alt_os::socket::{holding, listeners, listening_of};
    let dir = alt_os::temp::tempdir().unwrap();
    let bound = dir.path().join("first");
    let listener = UnixListener::bind(&bound).unwrap();
    let renamed = dir.path().join("second");
    std::fs::rename(&bound, &renamed).unwrap();
    let this = std::process::id();
    let found = listeners(dir.path());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].process, &found[0].path), (this, &bound));
    assert_eq!(listening_of(this), vec![found[0].socket]);
    assert_eq!(holding(&[found[0].socket]), vec![this]);
    // a socket bound there afterwards is another
    let again = UnixListener::bind(&bound).unwrap();
    let both = listeners(dir.path());
    assert_eq!(both.len(), 2, "{both:?}");
    assert_ne!(both[0].socket, both[1].socket);
    drop((listener, again));
    assert_eq!(listeners(dir.path()), Vec::new());
    assert_eq!(holding(&[found[0].socket]), Vec::<u32>::new());
}

tests![
    the_end_of_a_process_is_told_of_and_nothing_before_it,
    a_wait_for_a_process_lasts_as_long_as_it_is_asked_to,
    a_signal_a_process_discards_is_told_from_one_it_does_not,
    the_process_that_holds_a_socket_that_listens_is_found_by_where_it_was_bound,
];
