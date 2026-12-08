use super::*;

/// The daemon is just another participant on the store: it serves reads while
/// several outside processes commit concurrently (relaxed durability removes
/// the fsync spacing that would otherwise hide races). No corruption, no lost
/// commits, no stale/failed daemon read.
#[test]
fn daemon_reads_stay_coherent_under_concurrent_external_writers() {
    let repo = crate::scene::Scene::new();
    let trees = crate::scene::Scene::new();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("f.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    const N: usize = 4;
    const ROUNDS: usize = 8;
    let mut tree_v = Vec::new();
    for w in 0..N {
        let br = format!("b{w}");
        ok(alt(root, &["branch", &br]));
        let tree = trees.path().join(format!("w{w}"));
        ok(alt(
            root,
            &[
                "workspace",
                "add",
                &format!("w{w}"),
                tree.to_str().unwrap(),
                &br,
            ],
        ));
        tree_v.push(tree);
    }

    let d = Daemon::start(&root.join(".alt"));

    // writers commit back-to-back in their own processes; meanwhile a reader
    // thread hammers the daemon with native reads that must never error
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = {
        let sock = d.sock.clone();
        let root = root.to_path_buf();
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut reads = 0u32;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                // open a fresh connection per request (daemon: one cmd/conn)
                if let Ok(mut s) = alt_os::socket::connect_at_once(&sock) {
                    let req = Request {
                        args: vec!["branch".into(), "--json".into()],
                        cwd: root.clone(),
                        env: vec![("USER".into(), "tester".into())],
                        id: None,
                        drawn: false,
                    };
                    if daemon::write_frame(&mut s, &req.encode()).is_ok() {
                        let mut hdr = [0u8; 4];
                        if s.read_exact(&mut hdr).is_ok() {
                            let n = u32::from_le_bytes(hdr) as usize;
                            let mut buf = vec![0u8; n];
                            s.read_exact(&mut buf).unwrap();
                            let resp = Response::decode(&buf).unwrap();
                            assert_eq!(
                                resp.exit_code,
                                0,
                                "daemon read errored mid-stress: {}",
                                String::from_utf8_lossy(&resp.stderr)
                            );
                            reads += 1;
                        }
                    }
                }
            }
            reads
        })
    };

    for r in 0..ROUNDS {
        let handles: Vec<_> = tree_v
            .iter()
            .cloned()
            .map(|tree| {
                std::thread::spawn(move || {
                    std::fs::write(tree.join("f.txt"), format!("round {r}\n")).unwrap();
                    let add = crate::alt_command()
                        .current_dir(&tree)
                        .env("ALT_NO_DAEMON", "1")
                        .env("GIT_AUTHOR_NAME", "tester")
                        .env("GIT_AUTHOR_EMAIL", "t@e")
                        .env("ALT_RELAXED_DURABILITY", "1")
                        .args(["add", "."])
                        .status()
                        .unwrap();
                    assert!(add.success(), "add failed");
                    let commit = crate::alt_command()
                        .current_dir(&tree)
                        .env("ALT_NO_DAEMON", "1")
                        .env("GIT_AUTHOR_NAME", "tester")
                        .env("GIT_AUTHOR_EMAIL", "t@e")
                        .env("ALT_RELAXED_DURABILITY", "1")
                        .args(["commit", "-m", "work"])
                        .status()
                        .unwrap();
                    assert!(commit.success(), "commit failed");
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    }

    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let reads = reader.join().unwrap();
    assert!(reads > 0, "the reader never completed a request");

    // every branch holds base + ROUNDS commits and the store reads back cleanly
    for w in 0..N {
        let log = ok(alt(root, &["log", "--json", &format!("b{w}")]));
        let commits = log.matches("\"oid\"").count();
        assert_eq!(commits, ROUNDS + 1, "b{w} lost commits: {log}");
    }
    // and the daemon still serves a final coherent read of all branches
    let r = d.run(root, &["branch", "--json"]);
    assert_eq!(r.exit_code, 0, "stderr: {}", err_str(&r));
    for w in 0..N {
        assert!(
            out_str(&r).contains(&format!("\"b{w}\"")),
            "{}",
            out_str(&r)
        );
    }
}

/// Bench (manual): concurrent-commit throughput through the daemon — the
/// "beat git-default" judgment for the whole daemon line. Commits are
/// fsync-bound; the daemon holds the store open (no per-command open) and its
/// in-process group commit coalesces the fsyncs of commits that overlap in
/// flight, so aggregate throughput climbs with concurrency past the serial
/// one-fsync-per-commit rate. git, by contrast, opens the repo and forks a
/// process per `git commit` and serializes on the index lock, so its commit rate
/// is single-threaded.
///
/// To compare apples to apples with `git commit --allow-empty`, the timed loop is commit-only:
/// each workspace stages once up front, then commits repeatedly (each commit
/// writes a fresh commit object on its branch — the fsync-bound path — without a
/// re-`add` round-trip). Prints commits/sec at a range of concurrency levels;
/// not an assertion (fsync timing is hardware-dependent and the fast tier forbids
/// ratio assertions). Run:
///   ALT_BENCH=1 RUST_TEST_NOCAPTURE=1 scripts/gate.sh corpus -p alt-cli --test it --filter daemon_server::stress::daemon_commit_throughput --exact --release
#[test]
#[ignore = "bench: set ALT_BENCH=1, run by hand in release"]
fn daemon_commit_throughput() {
    if std::env::var("ALT_BENCH").as_deref() != Ok("1") {
        eprintln!("daemon_commit_throughput: skipped (set ALT_BENCH=1 to run)");
        return;
    }
    // each concurrency level commits into its own pool of workspaces so writers
    // never contend on the same branch (that would serialize on a ref conflict,
    // not on fsync — we want to measure the fsync coalescing)
    fn measure(concurrency: usize, rounds: usize) -> f64 {
        let repo = crate::scene::Scene::new();
        let trees = crate::scene::Scene::new();
        let root = repo.path();
        ok(alt(root, &["init", "."]));
        std::fs::write(root.join("f.txt"), "base\n").unwrap();
        ok(alt(root, &["add", "."]));
        ok(alt(root, &["commit", "-m", "base"]));

        let mut trees_v = Vec::new();
        for w in 0..concurrency {
            let br = format!("c{w}");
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
            // stage once up front so the timed loop is commit-only (matching a
            // `git commit --allow-empty`); the staged content stays the index
            // for every commit in the loop
            std::fs::write(tree.join("f.txt"), format!("w{w} staged\n")).unwrap();
            ok(alt(&tree, &["add", "."]));
            trees_v.push(tree);
        }

        let d = Daemon::start(&root.join(".alt"));
        let start = Instant::now();
        let handles: Vec<_> = trees_v
            .into_iter()
            .map(|tree| {
                let sock = d.sock.clone();
                std::thread::spawn(move || {
                    for _ in 0..rounds {
                        let c = run_as(
                            &sock,
                            &tree,
                            &["commit", "--allow-empty", "-m", "x"],
                            "bench",
                        );
                        assert_eq!(c.exit_code, 0, "commit: {}", err_str(&c));
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let elapsed = start.elapsed().as_secs_f64();
        (concurrency * rounds) as f64 / elapsed
    }

    const ROUNDS: usize = 40;
    for concurrency in [1usize, 2, 4, 8, 16, 32] {
        let rate = measure(concurrency, ROUNDS);
        println!("daemon commit throughput: concurrency={concurrency:>2}  {rate:>8.1} commits/s");
    }
}
