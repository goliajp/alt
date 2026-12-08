use super::*;

/// Closing the CP-IC "done-but-unverified" item: when the operator edits
/// `.alt/policy` while the daemon is running, the *next* request picks up
/// the new rule. Tests the per-request `Store::refresh` re-read end-to-end
/// — same daemon process, same socket, just policy bytes changing.
#[test]
fn daemon_picks_up_policy_edits_on_the_next_request() {
    let repo = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("f.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    let d = Daemon::start(&root.join(".alt"));

    // step 1: no policy → write through the daemon goes through
    let env = vec![
        ("GIT_AUTHOR_NAME".into(), "rover".into()),
        ("GIT_AUTHOR_EMAIL".into(), "rover@e".into()),
        ("GIT_COMMITTER_NAME".into(), "tester".into()),
        ("GIT_COMMITTER_EMAIL".into(), "t@e".into()),
        ("USER".into(), "operator".into()),
        ("ALT_PRINCIPAL_KIND".into(), "agent".into()),
        ("ALT_PRINCIPAL_ID".into(), "rover".into()),
    ];
    let pre = run_with_env(&d.sock, root, &["branch", "before-policy"], env.clone());
    assert_eq!(pre.exit_code, 0, "pre-policy write: {}", err_str(&pre));

    // step 2: operator drops in a restricting policy *while the daemon runs*
    std::fs::write(root.join(".alt/policy"), "agent:rover -> read-only\n").unwrap();

    // step 3: the very next request sees the new policy — no daemon restart
    let post = run_with_env(&d.sock, root, &["branch", "after-policy"], env);
    assert_ne!(
        post.exit_code, 0,
        "edited policy must take effect immediately"
    );
    assert!(
        err_str(&post).contains("capability denied"),
        "expected denial reason in stderr: {}",
        err_str(&post)
    );
}

/// The daemon enforces the same capability gate the direct CLI does — a
/// restricted agent's write is denied at the daemon socket, the response
/// reports it as a daemon-level error, and nothing lands in the op log
/// (the gate fires before any oplog/idempotency state is touched).
#[test]
fn daemon_enforces_capability_policy_for_restricted_agent() {
    let repo = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("f.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    std::fs::write(root.join(".alt/policy"), "agent:rover -> read-only\n").unwrap();

    let d = Daemon::start(&root.join(".alt"));
    let oplen_before = crate::op_log::op_count(root);

    // restricted agent's write goes through the daemon socket — denied
    let env = vec![
        ("GIT_AUTHOR_NAME".into(), "rover".into()),
        ("GIT_AUTHOR_EMAIL".into(), "rover@e".into()),
        ("GIT_COMMITTER_NAME".into(), "tester".into()),
        ("GIT_COMMITTER_EMAIL".into(), "t@e".into()),
        ("USER".into(), "operator".into()),
        ("ALT_PRINCIPAL_KIND".into(), "agent".into()),
        ("ALT_PRINCIPAL_ID".into(), "rover".into()),
    ];
    let resp = run_with_env(&d.sock, root, &["branch", "rover-feat"], env.clone());
    assert_ne!(resp.exit_code, 0, "expected daemon to refuse the write");
    let stderr = err_str(&resp);
    assert!(
        stderr.contains("capability denied"),
        "daemon should surface the denial reason: {stderr}"
    );

    // the same agent's read still goes through the daemon (the policy is
    // write-only by intent, gate is silent on reads)
    let read = run_with_env(&d.sock, root, &["status"], env);
    assert_eq!(read.exit_code, 0, "reads stay allowed: {}", err_str(&read));

    // the rejected write left no op log entry — zero on-disk side effect
    drop(d);
    let oplen_after = crate::op_log::op_count(root);
    assert_eq!(
        oplen_after, oplen_before,
        "denied write must not append any op"
    );
}

/// Git-layer reads (`log`, `rev-parse`) served by the daemon resolve `HEAD`
/// in the requesting workspace, not the daemon's default one.
#[test]
fn daemon_history_reads_follow_the_requesting_workspace() {
    let repo = crate::scene::Scene::new();
    let trees = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("a.txt"), "main\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "on main"]));
    ok(alt(root, &["branch", "feat"]));
    let wt = trees.path().join("ws");
    ok(alt(
        root,
        &["workspace", "add", "ws", wt.to_str().unwrap(), "feat"],
    ));
    std::fs::write(wt.join("a.txt"), "feat\n").unwrap();
    ok(alt(&wt, &["add", "."]));
    ok(alt(&wt, &["commit", "-m", "on feat"]));

    let d = Daemon::start(&root.join(".alt"));
    let r = d.run(&wt, &["log", "-n", "1"]);
    assert_eq!(r.exit_code, 0, "{}", err_str(&r));
    assert!(out_str(&r).contains("on feat"), "{}", out_str(&r));
    let r = d.run(&wt, &["rev-parse", "HEAD"]);
    assert_eq!(out_str(&r), ok(alt(root, &["rev-parse", "feat"])));
    let r = d.run(root, &["log", "-n", "1"]);
    assert!(out_str(&r).contains("on main"), "{}", out_str(&r));
}

#[test]
fn protected_override_is_per_request_in_a_warm_daemon() {
    let root = crate::scene::Scene::new();
    ok(alt(root.path(), &["init", "."]));
    std::fs::write(root.path().join("a.txt"), "base\n").unwrap();
    ok(alt(root.path(), &["add", "."]));
    ok(alt(root.path(), &["commit", "-m", "base"]));
    ok(alt(root.path(), &["flow", "init"]));
    let daemon = Daemon::start(&root.path().join(".alt"));
    let exchange = |request: &Request| {
        let mut stream = alt_os::socket::connect_at_once(&daemon.sock).unwrap();
        daemon::write_frame(&mut stream, &request.encode()).unwrap();
        Response::decode(&daemon::read_frame(&mut stream).unwrap()).unwrap()
    };
    let mut request = Request {
        args: ["commit", "-m", "override", "--allow-empty", "--json"]
            .map(str::to_owned)
            .to_vec(),
        cwd: root.path().to_owned(),
        env: crate::TEST_SIGNING
            .into_iter()
            .chain([("USER", "tester"), ("ALT_PROTECTED_OVERRIDE", "1")])
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
        id: Some([90; 16]),
        drawn: false,
    };
    let first = exchange(&request);
    assert_eq!(first.exit_code, 0, "{}", err_str(&first));
    request
        .env
        .retain(|(key, _)| key != "ALT_PROTECTED_OVERRIDE");
    request.id = Some([91; 16]);
    let second = exchange(&request);
    assert_eq!(second.exit_code, 1, "{}", err_str(&second));
    let failure: alt_json::Value = alt_json::from_slice(&second.stderr).unwrap();
    assert_eq!(failure["error"]["kind"], "precondition_failed");
    assert_eq!(failure["error"]["outcome"], "not_applied");
}
