//! A command that speaks to the service for a task is run by the process of
//! its caller and by no daemon: the credential it speaks with is the one its
//! caller names, whatever the daemon of the repository was started with.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by closing gate"]
fn a_task_command_speaks_to_the_service_as_its_caller_beside_a_daemon_another_started() {
    let Signed {
        server,
        temp,
        own,
        work,
        ..
    } = Signed::new();
    let key = server.receipt_key();
    // her token, saved for a service that is not this one: no command speaks to this one with it
    let elsewhere = (
        "elsewhere.json",
        &*server.token,
        "alice",
        "http://127.0.0.1:1",
    );
    let elsewhere = credential(temp.path(), &key, elsewhere);
    let socket = work.join(".alt/daemon.sock");
    let listens = || std::os::unix::net::UnixStream::connect(&socket).is_ok();
    let connect = |name: &'static str| {
        let (url, key) = (server.url.as_str(), key.as_str());
        let to = ["task", "remote", "connect", name, "--url", url];
        let of = ["--repository", "repository", "--receipt-key", key];
        [&to[..], &of[..], &["--allow-loopback-http", "--json"]].concat()
    };
    // a daemon started by a caller that names one credential, then a caller that names the other
    for (theirs, hers, name) in [(&elsewhere, &own, "first"), (&own, &elsewhere, "second")] {
        let begun = std::time::Instant::now();
        while socket.exists() {
            assert!(begun.elapsed().as_secs() < 20, "the daemon stays");
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        asked(&work, Some(theirs), &["commit", "-m", "first"], true);
        assert!(listens(), "no daemon served the command");
        let (connected, said) = asked(&work, Some(hers), &connect(name), true);
        assert!(listens(), "the daemon is gone");
        assert_eq!(connected, hers == &own, "{said}");
        let binding = work.join(".alt/task-remotes").join(format!("{name}.json"));
        assert_eq!(binding.exists(), connected);
        if !connected {
            assert!(said.contains("different server origin"), "{said}");
        }
    }
}
