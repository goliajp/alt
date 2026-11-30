//! A daemon that listens where this client's own gave way, and is not
//! one to wait for: another build's, and one that is gone again.

use super::*;

/// The daemon another build started listens where this client's own gave
/// way: the client runs the command itself, and does not wait out the
/// time a daemon of its own has to say which it is.
#[test]
fn a_client_whose_daemon_gave_way_to_another_build_does_not_wait_for_it() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(
        dir.path(),
        ": > \"$1/spawned\"\nwhile [ ! -e \"$1/listening\" ]; do sleep 0.01; done\nexit 0",
    );
    // the process the other daemon is: alive, and not this test
    let mut other = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let (said, asks) = std::thread::scope(|scope| {
        let asks = scope.spawn(|| {
            wait_for(&alt_dir.join("spawned"));
            let listener = UnixListener::bind(alt_dir.join("daemon.sock")).unwrap();
            // it declares nothing this build needs of a daemon, in its
            // meta and to each client that asks
            let meta = format!("{}\n/another/altd\n1\n1\n\n\n", other.id());
            std::fs::write(alt_dir.join("daemon.meta"), &meta).unwrap();
            std::fs::write(alt_dir.join("listening"), "").unwrap();
            listener.set_nonblocking(true).unwrap();
            let mut asks = 0;
            while !alt_dir.join("answered").exists() {
                let Ok((mut client, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                client.set_nonblocking(false).unwrap();
                drop(asked(&mut client, &meta));
                asks += 1;
            }
            drop(listener);
            asks
        });
        let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
        std::fs::write(alt_dir.join("answered"), "").unwrap();
        (said, asks.join().unwrap())
    });
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    // a client that waits for the daemon to become its own asks it what
    // it is over and over, for as long as it gives a daemon to start
    assert_eq!(asks, 1);
}

/// Answers on `listener`, as the daemon of `bin`, each client that asks
/// until the test has its answer.
fn answers(listener: &UnixListener, bin: &Path, alt_dir: &Path) {
    listener.set_nonblocking(true).unwrap();
    while !alt_dir.join("answered").exists() {
        let Ok((mut client, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        client.set_nonblocking(false).unwrap();
        if asked(&mut client, &declared(bin)).is_some() {
            let answer = Response {
                exit_code: 0,
                stdout: b"answered by the daemon\n".to_vec(),
                stderr: Vec::new(),
            };
            write_frame(&mut client, &answer.encode()).unwrap();
        }
    }
}

/// Listens as a daemon that is gone once a client has asked it what it
/// is, and then as another in its place, which is the client's own.
/// How long it was until that one listened; none where no client asked.
fn gone_and_back(bin: &Path, alt_dir: &Path) -> Option<Duration> {
    let sock = alt_dir.join("daemon.sock");
    wait_for(&alt_dir.join("spawned"));
    let listener = UnixListener::bind(&sock).unwrap();
    std::fs::write(alt_dir.join("listening"), "").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut client = loop {
        match listener.accept() {
            Ok((client, _)) => break client,
            Err(_) if alt_dir.join("answered").exists() => return None,
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    client.set_nonblocking(false).unwrap();
    assert_eq!(read_frame(&mut client).unwrap(), HELLO);
    let gone = Instant::now();
    drop((client, listener));
    std::fs::remove_file(&sock).unwrap();
    let listener = UnixListener::bind(&sock).unwrap();
    claim(bin, alt_dir);
    let back = gone.elapsed();
    answers(&listener, bin, alt_dir);
    Some(back)
}

/// The daemon that listens where this client's own gave way is gone
/// before it says which it is, and the meta of a daemon of another build
/// is still there from before: the client runs the command itself then,
/// and does not wait for a meta nobody will write. A daemon that comes
/// to listen there afterwards and says it is the client's own is one
/// the client no longer waits for: it does not answer the command.
#[test]
fn a_client_does_not_wait_for_a_daemon_that_listened_and_is_gone() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(
        dir.path(),
        ": > \"$1/spawned\"\nwhile [ ! -e \"$1/listening\" ]; do sleep 0.01; done\nexit 0",
    );
    let mut left = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let meta = format!("{}\n/another/altd\n1\n1\n\n\n", left.id());
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let (said, asked) = std::thread::scope(|scope| {
        let asked = scope.spawn(|| gone_and_back(&bin, &alt_dir));
        let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
        std::fs::write(alt_dir.join("answered"), "").unwrap();
        (said, asked.join().unwrap())
    });
    left.kill().unwrap();
    left.wait().unwrap();
    let back = asked.expect("the client asked no daemon what it is");
    // a client that waited on would have run the command itself as well,
    // once the time it gives a daemon was over: the two are told apart
    // only where the other daemon was there within that time
    let given = Duration::from_secs(5);
    assert!(back < given, "the other daemon listened after {back:?}");
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
}
