//! A program started while another thread makes a socket gets none of
//! the descriptors of this process it was not handed: one closed here
//! is closed once every start of a program begun before has returned,
//! in any thread. Not sooner: where a program is started by `fork`, as
//! on Linux, its process holds a copy of every descriptor of this one
//! until it runs the program, and a start returns only once it does.

use super::{Child, Command, Stdio};
use crate::socket::{connect_at_once, peer_closed};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// How many starts of a program one thread began, and how many returned.
#[derive(Default)]
struct Starts {
    begun: AtomicUsize,
    returned: AtomicUsize,
    stop: AtomicBool,
}

/// The starts of every thread of these tests that starts programs: the
/// tests run at once, and a start in one copies what the other closes.
static EVERY: Mutex<Vec<&'static Starts>> = Mutex::new(Vec::new());

/// Waits for every start begun so far, in any thread, to return. Each
/// thread starts one program at a time, so that one of its starts has
/// returned once as many returned as had begun.
fn settled() {
    let every = EVERY.lock().unwrap().clone();
    for starts in every {
        let begun = starts.begun.load(SeqCst);
        while starts.returned.load(SeqCst) < begun {
            std::hint::spin_loop();
        }
    }
}

/// Starts short programs, a few at a time, until told to stop.
fn start_programs(starts: &Starts) {
    let mut running: Vec<Child> = Vec::new();
    while !starts.stop.load(SeqCst) {
        running.retain_mut(|child| child.try_wait().unwrap().is_none());
        if running.len() < 32 {
            starts.begun.fetch_add(1, SeqCst);
            let child = Command::new("sleep")
                .arg("0.2")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            starts.returned.fetch_add(1, SeqCst);
            running.push(child);
        }
    }
    for mut child in running {
        child.wait().unwrap();
    }
}

/// Runs `round` over and over for a few seconds while programs start:
/// the first round that finds what it closed still open ends the test.
fn while_programs_start(mut round: impl FnMut(usize) -> Result<(), String>) {
    let starts: &'static Starts = Box::leak(Box::default());
    EVERY.lock().unwrap().push(starts);
    std::thread::scope(|scope| {
        scope.spawn(|| start_programs(starts));
        let until = Instant::now() + Duration::from_secs(5);
        let mut found = Ok(());
        let mut rounds = 0;
        while found.is_ok() && Instant::now() < until {
            found = round(rounds);
            rounds += 1;
        }
        starts.stop.store(true, SeqCst);
        if let Err(found) = found {
            panic!("round {rounds}: {found}");
        }
    });
}

#[test]
fn a_socket_closed_while_programs_start_takes_no_connection() {
    let dir = crate::temp::tempdir().unwrap();
    while_programs_start(|round| {
        let sock = dir.path().join(format!("s{}", round % 64));
        let _ = std::fs::remove_file(&sock);
        drop(UnixListener::bind(&sock).unwrap());
        settled();
        match connect_at_once(&sock) {
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => Ok(()),
            reached => Err(format!("a closed socket answered: {reached:?}")),
        }
    });
}

#[test]
fn a_connection_closed_while_programs_start_is_closed_for_its_peer() {
    let dir = crate::temp::tempdir().unwrap();
    let listener = UnixListener::bind(dir.path().join("s")).unwrap();
    while_programs_start(|_| {
        let client = UnixStream::connect(dir.path().join("s")).unwrap();
        drop(listener.accept().unwrap().0);
        settled();
        match peer_closed(&client) {
            true => Ok(()),
            false => Err("a closed connection is open for its peer".to_owned()),
        }
    });
}
