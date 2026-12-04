//! Daemons of this build started at once for one repository.

use std::process::ExitStatus;
use std::sync::mpsc::{Sender, channel};

use super::*;

/// Starts the `altd` of `bin` for `alt_dir` as the `n`th: what it says
/// goes to a file of its own, and a thread of its own waits for it and
/// says on `said` how it ended. Its number is given back.
fn start(
    dir: &Scene,
    bin: &Path,
    alt_dir: &Path,
    n: usize,
    said: &Sender<(usize, ExitStatus)>,
) -> u32 {
    let told = std::fs::File::create(dir.path().join(format!("told-{n}"))).unwrap();
    let mut altd = alt_os::process::Command::new(bin.join("altd"));
    altd.arg(alt_dir).env("ALT_DAEMON_IDLE_MS", "60000");
    let mut altd = altd.stderr(told).spawn().unwrap();
    dir.note(altd.id());
    let (said, id) = (said.clone(), altd.id());
    std::thread::spawn(move || said.send((n, altd.wait().unwrap())));
    id
}

/// Two `altd` started at once for a repository: one serves it, at the
/// socket a client reaches, and the other ends and says why. Neither is
/// idle long enough to leave by itself: the one that serves is ended by
/// the test, and each end is told of by the wait for it.
#[test]
fn of_two_daemons_started_at_once_one_serves_where_a_client_reaches_it() {
    let dir = Scene::new();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = real_programs(&dir);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let (said, ended) = channel();
    let started: Vec<u32> = (0..2)
        .map(|n| start(&dir, &bin, &alt_dir, n, &said))
        .collect();
    let (n, refused) = ended
        .recv_timeout(Duration::from_secs(30))
        .expect("neither daemon ended");
    assert!(!refused.success());
    let told = std::fs::read_to_string(dir.path().join(format!("told-{n}"))).unwrap();
    assert!(
        told.contains("a daemon is already running for this repository"),
        "{told}"
    );
    let serving = started[1 - n];
    // the other says which it is once it listens, which it may not yet
    let until = Instant::now() + Duration::from_secs(30);
    while alt_cli::daemon_meta::process(&alt_dir) != Some(serving) {
        assert!(
            Instant::now() < until,
            "the daemon left never said which it is"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let reached = alt_cli::daemon_meta::reach(&alt_dir.join("daemon.sock"));
    assert!(matches!(reached, alt_cli::daemon_meta::Reached::Taken(_)));
    drop(reached);
    let answered = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&answered.stdout), head);
    assert_eq!(String::from_utf8_lossy(&answered.stderr), "");
    // by a descriptor of the process where there is one: its number may
    // be another's should it have ended by now
    let exit = alt_os::process::Exit::watch(serving)
        .unwrap()
        .expect("the daemon that serves ended");
    exit.signal(alt_os::sys::SIGTERM).unwrap();
    let left = ended
        .recv_timeout(Duration::from_secs(30))
        .expect("the daemon that serves goes on");
    assert_eq!(left.0, 1 - n);
    dir.ended();
}
