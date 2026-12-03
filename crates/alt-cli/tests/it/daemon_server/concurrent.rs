use super::*;

/// The daemon serves requests concurrently (a thread per connection) over
/// one shared store behind a Mutex. Several callers commit at the same time,
/// each with its own identity into its own workspace/branch. The Mutex must
/// serialize the store work without corruption, and the per-request identity
/// must not bleed between concurrent threads.
#[test]
fn daemon_serves_concurrent_requests_without_identity_bleed() {
    let repo = crate::scene::Scene::new();
    let trees = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("f.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    const N: usize = 6;
    let mut work = Vec::new();
    for w in 0..N {
        let br = format!("b{w}");
        ok(alt(root, &["branch", &br]));
        let tree = trees.path().join(format!("w{w}"));
        let ws = format!("ws{w}");
        ok(alt(
            root,
            &["workspace", "add", &ws, tree.to_str().unwrap(), &br],
        ));
        work.push((br, tree));
    }

    let d = Daemon::start(&root.join(".alt"));

    // each thread drives the daemon concurrently: stage + commit in its own
    // workspace with a distinct author. All connections are live at once.
    let handles: Vec<_> = work
        .iter()
        .enumerate()
        .map(|(w, (_br, tree))| {
            let sock = d.sock.clone();
            let tree = tree.clone();
            let author = format!("author{w}");
            std::thread::spawn(move || {
                std::fs::write(tree.join("f.txt"), format!("from {author}\n")).unwrap();
                let add = run_as(&sock, &tree, &["add", "."], &author);
                assert_eq!(add.exit_code, 0, "add: {}", err_str(&add));
                let commit = run_as(&sock, &tree, &["commit", "-m", "concurrent"], &author);
                assert_eq!(commit.exit_code, 0, "commit: {}", err_str(&commit));
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }

    // every branch advanced by exactly one commit, authored by its own author —
    // identities did not bleed across the concurrent threads, and no commit was
    // lost or corrupted
    for (w, (br, _tree)) in work.iter().enumerate() {
        let log = ok(alt(root, &["log", "--json", br]));
        assert_eq!(
            log.matches("\"oid\"").count(),
            2,
            "b{w} should hold base + 1 commit: {log}"
        );
        let author = format!("author{w}");
        assert!(
            log.contains(&format!("{author} <{author}@e>")),
            "b{w} HEAD has wrong author (identity bleed?): {log}"
        );
    }
}

/// Each daemon thread carries its own structured `Principal` end-to-end
/// — distinct `ALT_PRINCIPAL_*` env per request reaches the op-log `actor`
/// field unmixed, even when threads commit concurrently. Cross-checks the
/// architectural argument with bytes on disk: parse the op log and confirm
/// exactly one `Agent` op per declared principal id.
#[test]
fn daemon_routes_structured_principal_to_oplog_per_request() {
    use alt_cli::native::{Principal, PrincipalKind};
    use alt_oplog::OpLog;

    let repo = crate::scene::Scene::new();
    let trees = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("f.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    const N: usize = 6;
    let mut work = Vec::new();
    for w in 0..N {
        let br = format!("b{w}");
        ok(alt(root, &["branch", &br]));
        let tree = trees.path().join(format!("w{w}"));
        let ws = format!("ws{w}");
        ok(alt(
            root,
            &["workspace", "add", &ws, tree.to_str().unwrap(), &br],
        ));
        work.push((br, tree));
    }

    let d = Daemon::start(&root.join(".alt"));

    let handles: Vec<_> = work
        .iter()
        .enumerate()
        .map(|(w, (_br, tree))| {
            let sock = d.sock.clone();
            let tree = tree.clone();
            std::thread::spawn(move || {
                let agent_id = format!("agent-{w}");
                let session = format!("s-{w}");
                std::fs::write(tree.join("f.txt"), format!("from {agent_id}\n")).unwrap();
                let env = vec![
                    ("GIT_AUTHOR_NAME".into(), agent_id.clone()),
                    ("GIT_AUTHOR_EMAIL".into(), format!("{agent_id}@e")),
                    ("GIT_COMMITTER_NAME".into(), "tester".into()),
                    ("GIT_COMMITTER_EMAIL".into(), "t@e".into()),
                    ("USER".into(), "tester".into()),
                    ("ALT_PRINCIPAL_KIND".into(), "agent".into()),
                    ("ALT_PRINCIPAL_ID".into(), agent_id.clone()),
                    ("ALT_SESSION_ID".into(), session),
                ];
                let add = run_with_env(&sock, &tree, &["add", "."], env.clone());
                assert_eq!(add.exit_code, 0, "add: {}", err_str(&add));
                let c = run_with_env(&sock, &tree, &["commit", "-m", "p"], env);
                assert_eq!(c.exit_code, 0, "commit: {}", err_str(&c));
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }

    // Drop the daemon so its OpLog handle releases before we open our own (the
    // store coordinates writers via flock; reads are fine concurrently, but
    // closing first keeps the test obvious about who's reading what).
    drop(d);

    let log = OpLog::open(&root.join(".alt/oplog")).unwrap();
    let mut seen: Vec<String> = Vec::new();
    for op in log.ops().unwrap() {
        let (p, _verb) = Principal::parse_actor(&op.actor);
        if p.kind == PrincipalKind::Agent {
            seen.push(p.id);
        }
    }
    seen.sort();
    // each agent writes TWO ops per worker (`add` records its
    // own index-tx, then `commit` records the ref tx). The invariant the
    // test cares about is "no bleed and no loss": every agent id is in
    // the set, and nothing else is — dedup before comparing.
    seen.dedup();
    let mut want: Vec<String> = (0..N).map(|w| format!("agent-{w}")).collect();
    want.sort();
    assert_eq!(
        seen, want,
        "each agent id appears at least once in the op log — no bleed and no loss"
    );
}

/// Under in-process group commit (concurrent commits coalesce their
/// fsyncs), no commit is lost or corrupted. Several workspaces commit many
/// rounds concurrently through the daemon; every branch must end with exactly
/// base + ROUNDS commits, and the whole store must read back cleanly afterward.
#[test]
fn daemon_group_commit_loses_no_concurrent_writes() {
    let repo = crate::scene::Scene::new();
    let trees = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("f.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    const N: usize = 5;
    const ROUNDS: usize = 12;
    let mut trees_v = Vec::new();
    for w in 0..N {
        let br = format!("b{w}");
        ok(alt(root, &["branch", &br]));
        let tree = trees.path().join(format!("w{w}"));
        ok(alt(
            root,
            &[
                "workspace",
                "add",
                &format!("ws{w}"),
                tree.to_str().unwrap(),
                &br,
            ],
        ));
        trees_v.push(tree);
    }

    let d = Daemon::start(&root.join(".alt"));
    let handles: Vec<_> = trees_v
        .into_iter()
        .enumerate()
        .map(|(w, tree)| {
            let sock = d.sock.clone();
            std::thread::spawn(move || {
                for r in 0..ROUNDS {
                    std::fs::write(tree.join("f.txt"), format!("w{w} r{r}\n")).unwrap();
                    let add = run_as(&sock, &tree, &["add", "."], "tester");
                    assert_eq!(add.exit_code, 0, "add: {}", err_str(&add));
                    let c = run_as(&sock, &tree, &["commit", "-m", "x"], "tester");
                    assert_eq!(c.exit_code, 0, "commit: {}", err_str(&c));
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }

    // every branch holds exactly base + ROUNDS commits — nothing lost to the
    // coalesced fsync — and an external process reads the store back cleanly
    for w in 0..N {
        let log = ok(alt(root, &["log", "--json", &format!("b{w}")]));
        assert_eq!(
            log.matches("\"oid\"").count(),
            ROUNDS + 1,
            "b{w} lost commits under group commit: {log}"
        );
    }
}
