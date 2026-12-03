//! Daemons of this build started at once for one repository.

use std::process::Child;

use super::*;

/// Two `altd` started at once for a repository: one serves it, at the
/// socket a client reaches, and the other ends and says why.
#[test]
fn of_two_daemons_started_at_once_one_serves_where_a_client_reaches_it() {
    let dir = Scene::new();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = real_programs(&dir);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    // what each says goes to a file of its own: the one that serves
    // goes on after the test has read what the other said
    let start = |n: usize| {
        let told = std::fs::File::create(dir.path().join(format!("told-{n}"))).unwrap();
        let mut altd = std::process::Command::new(bin.join("altd"));
        altd.arg(&alt_dir).env("ALT_DAEMON_IDLE_MS", "3000");
        let altd = altd.stderr(told).spawn().unwrap();
        dir.note(altd.id());
        (n, altd)
    };
    let mut started: Vec<(usize, Child)> = vec![start(0), start(1)];
    let until = Instant::now() + Duration::from_secs(30);
    let ended = loop {
        let ended = started
            .iter_mut()
            .position(|(_, altd)| altd.try_wait().unwrap().is_some());
        if let Some(ended) = ended {
            break ended;
        }
        assert!(Instant::now() < until, "neither daemon ended");
        std::thread::sleep(Duration::from_millis(10));
    };
    let (n, mut refused) = started.remove(ended);
    assert!(!refused.wait().unwrap().success());
    let told = std::fs::read_to_string(dir.path().join(format!("told-{n}"))).unwrap();
    assert!(
        told.contains("a daemon is already running for this repository"),
        "{told}"
    );
    let (_, serving) = started.pop().unwrap();
    // the other says which it is once it listens, which it may not yet
    let until = Instant::now() + Duration::from_secs(30);
    while alt_cli::daemon_meta::process(&alt_dir) != Some(serving.id()) {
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
    // it leaves once it is idle
    drop(serving);
    dir.ended();
}
