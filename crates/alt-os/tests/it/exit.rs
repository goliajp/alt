//! The end of a process as the system tells of it, the signals a process
//! discards, and the processes that hold a socket that listens.

use alt_os::process::{self, Exit};
use alt_os::sys;
use std::os::unix::net::UnixListener;
use std::process::{Command, Stdio};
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

fn a_signal_a_process_discards_is_told_from_one_it_does_not() {
    let this = std::process::id();
    assert!(!process::ignores(this, sys::SIGPIPE));
    sys::ignore_signal(sys::SIGPIPE);
    assert!(process::ignores(this, sys::SIGPIPE));
    assert!(!process::ignores(this, sys::SIGTERM));
    assert!(!process::ignores(0x7fff_fff0, sys::SIGPIPE));
}

fn the_process_that_holds_a_socket_that_listens_is_found_by_where_it_was_bound() {
    let dir = alt_os::temp::tempdir().unwrap();
    let bound = dir.path().join("first");
    let listener = UnixListener::bind(&bound).unwrap();
    let renamed = dir.path().join("second");
    std::fs::rename(&bound, &renamed).unwrap();
    let this = std::process::id();
    assert_eq!(alt_os::socket::listening_at(&[&bound]), vec![this]);
    assert_eq!(alt_os::socket::listening_at(&[&renamed]), Vec::<u32>::new());
    drop(listener);
    assert_eq!(alt_os::socket::listening_at(&[&bound]), Vec::<u32>::new());
}

tests![
    the_end_of_a_process_is_told_of_and_nothing_before_it,
    a_signal_a_process_discards_is_told_from_one_it_does_not,
    the_process_that_holds_a_socket_that_listens_is_found_by_where_it_was_bound,
];
