use super::*;

/// A keyed write sent twice to one daemon applies once. The second send
/// (same id) hits the in-memory idempotency index, so the daemon acks it without
/// re-running — exactly one commit lands.
#[test]
fn a_keyed_write_sent_twice_to_one_daemon_applies_once() {
    let repo = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));
    stage_one(root);

    let d = Daemon::start(&root.join(".alt"));
    let id = Some([9u8; 16]);

    let first = run_keyed(&d.sock, root, &["commit", "-m", "once"], "tester", id);
    assert_eq!(first.exit_code, 0, "first: {}", err_str(&first));

    // same id again: the daemon detects it as already applied and acks
    let retry = run_keyed(&d.sock, root, &["commit", "-m", "once"], "tester", id);
    assert_eq!(retry.exit_code, 0, "retry: {}", err_str(&retry));
    assert_eq!(
        retry, first,
        "retry must reproduce the complete original response"
    );

    // exactly one new commit on top of base — the retry did not double-apply
    let log = ok(alt(root, &["log", "--json"]));
    assert_eq!(
        log.matches("\"oid\"").count(),
        2,
        "the keyed retry double-wrote: {log}"
    );
}

/// The crux: the dedup index is durable, so a retry with the same id after
/// the daemon has *died and been replaced* still does not double-apply. This is
/// what an in-memory LRU could not give (it dies with the daemon); the index is
/// rebuilt by replay on open, so a fresh daemon sees the prior write as applied.
#[test]
fn a_keyed_write_retried_after_the_daemon_dies_does_not_double_apply() {
    let repo = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));
    stage_one(root);

    let alt_dir = root.join(".alt");
    let id = Some([42u8; 16]);

    // daemon #1 applies the keyed commit, then dies (dropped at the block end)
    let first = {
        let d1 = Daemon::start(&alt_dir);
        let r = run_keyed(&d1.sock, root, &["commit", "-m", "once"], "tester", id);
        assert_eq!(r.exit_code, 0, "first commit: {}", err_str(&r));
        r
    };
    let log1 = ok(alt(root, &["log", "--json"]));
    assert_eq!(
        log1.matches("\"oid\"").count(),
        2,
        "the first keyed commit should land: {log1}"
    );

    // daemon #2 is a fresh process: it rebuilds the dedup index from the durable
    // op log on open. The same id replayed must be acked, not re-run.
    let d2 = Daemon::start(&alt_dir);
    let retry = run_keyed(&d2.sock, root, &["commit", "-m", "once"], "tester", id);
    assert_eq!(retry.exit_code, 0, "retry: {}", err_str(&retry));
    assert_eq!(
        retry, first,
        "restart must preserve the complete original response"
    );

    // still exactly one commit — no double write across the daemon restart
    let log2 = ok(alt(root, &["log", "--json"]));
    assert_eq!(
        log2.matches("\"oid\"").count(),
        2,
        "double write across the daemon restart: {log2}"
    );
}

#[test]
fn lost_response_after_execution_replays_the_durable_bytes_after_restart() {
    let root = crate::scene::Scene::new();
    ok(alt(root.path(), &["init", "."]));
    std::fs::write(root.path().join("a.txt"), "staged\n").unwrap();
    ok(alt(root.path(), &["add", "."]));
    let id = [87; 16];
    let alt_dir = root.path().join(".alt");
    let directory = alt_dir.join("requests").join(alt_cli::machine::hex(&id));
    {
        let daemon = Daemon::start(&alt_dir);
        let req = Request {
            args: vec![
                "commit".into(),
                "-m".into(),
                "lost result".into(),
                "--json".into(),
            ],
            cwd: root.path().to_owned(),
            env: vec![
                ("GIT_AUTHOR_NAME".into(), "tester".into()),
                ("GIT_AUTHOR_EMAIL".into(), "tester@e".into()),
                ("GIT_COMMITTER_NAME".into(), "tester".into()),
                ("GIT_COMMITTER_EMAIL".into(), "t@e".into()),
                ("USER".into(), "tester".into()),
            ],
            id: Some(id),
            drawn: false,
        };
        let mut stream = alt_os::socket::connect_at_once(&daemon.sock).unwrap();
        daemon::write_frame(&mut stream, &req.encode()).unwrap();
        // Deliberately discard the response after a complete request frame.
        stream.shutdown(std::net::Shutdown::Both).unwrap();
        drop(stream);
        let deadline = Instant::now() + Duration::from_secs(30);
        while !directory.join("completed.json").exists() {
            assert!(
                Instant::now() < deadline,
                "command did not publish its receipt"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let recorded =
        Response::decode(&std::fs::read(directory.join("response.bin")).unwrap()).unwrap();
    let daemon = Daemon::start(&alt_dir);
    let retried = run_keyed(
        &daemon.sock,
        root.path(),
        &["commit", "-m", "lost result", "--json"],
        "tester",
        Some(id),
    );
    assert_eq!(retried, recorded);
    assert_eq!(retried.exit_code, 0);
    assert_eq!(
        ok(alt(root.path(), &["log", "--json"]))
            .matches("\"oid\"")
            .count(),
        1
    );
}

#[test]
fn concurrent_same_id_waits_for_the_receipt_without_holding_the_store_mutex() {
    let root = crate::scene::Scene::new();
    ok(alt(root.path(), &["init", "."]));
    std::fs::write(root.path().join("a.txt"), "staged\n").unwrap();
    ok(alt(root.path(), &["add", "."]));
    let daemon = Daemon::start(&root.path().join(".alt"));
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            start.wait();
            run_keyed(
                &daemon.sock,
                root.path(),
                &["commit", "-m", "once", "--json"],
                "tester",
                Some([89; 16]),
            )
        });
        start.wait();
        let second = run_keyed(
            &daemon.sock,
            root.path(),
            &["commit", "-m", "once", "--json"],
            "tester",
            Some([89; 16]),
        );
        let first = first.join().unwrap();
        assert_eq!(first.exit_code, 0, "{}", err_str(&first));
        assert_eq!(first, second);
    });
}
