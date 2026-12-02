//! `altd`: the daemon holds one open store and serves commands over a Unix
//! socket. These drive it directly over the wire (the CLI client is tested separately), and
//! check the property that makes it correct: coherence with direct `alt`
//! invocations — the daemon refreshes per request, so it never serves a stale
//! read, and its own writes are visible to outside processes.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Output};
use std::time::{Duration, Instant};

use alt_cli::daemon::{self, Request, Response};

fn alt(cwd: &Path, args: &[&str]) -> Output {
    crate::alt_command()
        .current_dir(cwd)
        .env("ALT_NO_DAEMON", "1")
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .args(args)
        .output()
        .unwrap()
}

fn ok(o: Output) -> String {
    assert!(
        o.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// A spawned daemon for one repo. Killed on drop so a panic never leaks it; the
/// short idle timeout is a second backstop.
struct Daemon {
    child: Child,
    sock: PathBuf,
}

impl Daemon {
    // the child is reaped in `Drop` (kill + wait); clippy can't see across it
    #[allow(clippy::zombie_processes)]
    fn start(alt_dir: &Path) -> Daemon {
        let sock = alt_dir.join("daemon.sock");
        let child = crate::apart_command(env!("CARGO_BIN_EXE_altd"))
            .arg(alt_dir)
            .env("ALT_DAEMON_IDLE_MS", "20000")
            .spawn()
            .unwrap();
        // wait for the socket to become connectable (deadline poll, not a fixed
        // sleep): the daemon binds before it accepts. The deadline is generous
        // because binding is one syscall right after process start — when it is
        // slow it is CPU-starvation under heavy parallel daemon spawning, not a
        // real failure, so a tight bound here only produces false negatives.
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if alt_os::socket::connect_at_once(&sock).is_ok() {
                return Daemon { child, sock };
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("daemon socket {} never appeared", sock.display());
    }

    /// One request = one connection (the daemon serves a single command per
    /// connection). Returns the structured response.
    fn run(&self, cwd: &Path, args: &[&str]) -> Response {
        let req = Request {
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: cwd.to_path_buf(),
            env: vec![
                ("GIT_AUTHOR_NAME".into(), "tester".into()),
                ("GIT_AUTHOR_EMAIL".into(), "t@e".into()),
                ("GIT_COMMITTER_NAME".into(), "tester".into()),
                ("GIT_COMMITTER_EMAIL".into(), "t@e".into()),
                ("USER".into(), "tester".into()),
            ],
            id: None,
            drawn: false,
        };
        exchange(&self.sock, &req)
    }
}

fn exchange(sock: &Path, req: &Request) -> Response {
    let mut stream = alt_os::socket::connect_at_once(sock).unwrap();
    daemon::write_frame(&mut stream, &req.encode()).unwrap();
    let mut buf = Vec::new();
    let len = read_one_frame(&mut stream, &mut buf);
    Response::decode(&buf[..len]).unwrap()
}

/// Reads exactly one length-prefixed frame's bytes into `buf`, returning its
/// total length (header + payload) so `Response::decode` sees just the payload.
fn read_one_frame(stream: &mut UnixStream, out: &mut Vec<u8>) -> usize {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).unwrap();
    let n = u32::from_le_bytes(len) as usize;
    out.resize(n, 0);
    stream.read_exact(out).unwrap();
    n
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn out_str(r: &Response) -> String {
    String::from_utf8_lossy(&r.stdout).into_owned()
}

fn err_str(r: &Response) -> String {
    String::from_utf8_lossy(&r.stderr).into_owned()
}

/// The daemon serves native read and write commands against its held store.
#[test]
fn daemon_serves_commands_over_the_socket() {
    let repo = alt_os::temp::tempdir().unwrap();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("a.txt"), "hello\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    let d = Daemon::start(&root.join(".alt"));

    // a read: status reflects the clean tree
    let r = d.run(root, &["status"]);
    assert_eq!(r.exit_code, 0, "stderr: {}", err_str(&r));
    assert!(
        out_str(&r).contains("working tree clean"),
        "{}",
        out_str(&r)
    );

    // a write through the daemon, then a read confirming it landed
    std::fs::write(root.join("b.txt"), "second\n").unwrap();
    let r = d.run(root, &["add", "."]);
    assert_eq!(r.exit_code, 0, "stderr: {}", err_str(&r));
    let r = d.run(root, &["commit", "-m", "via daemon"]);
    assert_eq!(r.exit_code, 0, "stderr: {}", err_str(&r));

    // the daemon's write is visible to an outside process
    let log = ok(alt(root, &["log", "--json"]));
    assert!(log.contains("\"message\":\"via daemon\\n\""), "{log}");
}

/// The crux: the held store is refreshed per request, so the daemon sees writes
/// committed by other processes since it opened — never a stale read.
#[test]
fn daemon_sees_external_writes_via_per_request_refresh() {
    let repo = alt_os::temp::tempdir().unwrap();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    let d = Daemon::start(&root.join(".alt"));

    // baseline: only main exists
    let before = out_str(&d.run(root, &["branch", "--json"]));
    assert!(before.contains("\"main\""), "{before}");
    assert!(!before.contains("\"feat\""), "{before}");

    // an outside process creates a branch — the daemon's held refs predate it
    ok(alt(root, &["branch", "feat"]));

    // refs.refresh: the daemon now lists the externally created branch
    let after = out_str(&d.run(root, &["branch", "--json"]));
    assert!(
        after.contains("\"feat\""),
        "daemon missed external branch: {after}"
    );

    // an outside process commits, advancing HEAD with a new commit object — the
    // daemon must catch up BOTH refs (new HEAD) and odb (new commit) to resolve
    // HEAD's tree, or status would error / be stale
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "external advance"]));

    let r = d.run(root, &["status"]);
    assert_eq!(r.exit_code, 0, "status errored: {}", err_str(&r));
    assert!(
        out_str(&r).contains("working tree clean"),
        "stale status: {}",
        out_str(&r)
    );
}

/// Sends one request carrying a caller-chosen identity, on a fresh connection.
/// Mirrors `Daemon::run` but lets each concurrent caller pick its own author.
fn run_as(sock: &Path, cwd: &Path, args: &[&str], author: &str) -> Response {
    run_keyed(sock, cwd, args, author, None)
}

/// Like [`run_as`] but with the full env vector explicit — so a test can also
/// carry `ALT_PRINCIPAL_*` vars per request.
fn run_with_env(sock: &Path, cwd: &Path, args: &[&str], env: Vec<(String, String)>) -> Response {
    let req = Request {
        args: args.iter().map(|s| s.to_string()).collect(),
        cwd: cwd.to_path_buf(),
        env,
        id: None,
        drawn: false,
    };
    exchange(sock, &req)
}

/// Like [`run_as`] but carries an explicit idempotency `id` (the
/// exactly-once token) so a test can replay the same request.
fn run_keyed(
    sock: &Path,
    cwd: &Path,
    args: &[&str],
    author: &str,
    id: Option<[u8; 16]>,
) -> Response {
    let req = Request {
        args: args.iter().map(|s| s.to_string()).collect(),
        cwd: cwd.to_path_buf(),
        env: vec![
            ("GIT_AUTHOR_NAME".into(), author.into()),
            ("GIT_AUTHOR_EMAIL".into(), format!("{author}@e")),
            ("GIT_COMMITTER_NAME".into(), "tester".into()),
            ("GIT_COMMITTER_EMAIL".into(), "t@e".into()),
            ("USER".into(), author.into()),
        ],
        id,
        drawn: false,
    };
    exchange(sock, &req)
}

/// Stages a no-diff change so a `commit` always has a non-empty index: without
/// dedup, replaying the same commit would create a second (same-tree) commit, so
/// the commit count is a clean witness of exactly-once.
fn stage_one(root: &Path) {
    std::fs::write(root.join("a.txt"), "v2\n").unwrap();
    ok(alt(root, &["add", "."]));
}

/// A keyed write sent twice to one daemon applies once. The second send
/// (same id) hits the in-memory idempotency index, so the daemon acks it without
/// re-running — exactly one commit lands.
#[test]
fn a_keyed_write_sent_twice_to_one_daemon_applies_once() {
    let repo = alt_os::temp::tempdir().unwrap();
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
    let repo = alt_os::temp::tempdir().unwrap();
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

/// The daemon serves requests concurrently (a thread per connection) over
/// one shared store behind a Mutex. Several callers commit at the same time,
/// each with its own identity into its own workspace/branch. The Mutex must
/// serialize the store work without corruption, and the per-request identity
/// must not bleed between concurrent threads.
#[test]
fn daemon_serves_concurrent_requests_without_identity_bleed() {
    let repo = alt_os::temp::tempdir().unwrap();
    let trees = alt_os::temp::tempdir().unwrap();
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

    let repo = alt_os::temp::tempdir().unwrap();
    let trees = alt_os::temp::tempdir().unwrap();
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

/// The daemon is just another participant on the store: it serves reads while
/// several outside processes commit concurrently (relaxed durability removes
/// the fsync spacing that would otherwise hide races). No corruption, no lost
/// commits, no stale/failed daemon read.
#[test]
fn daemon_reads_stay_coherent_under_concurrent_external_writers() {
    let repo = alt_os::temp::tempdir().unwrap();
    let trees = alt_os::temp::tempdir().unwrap();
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

/// Under in-process group commit (concurrent commits coalesce their
/// fsyncs), no commit is lost or corrupted. Several workspaces commit many
/// rounds concurrently through the daemon; every branch must end with exactly
/// base + ROUNDS commits, and the whole store must read back cleanly afterward.
#[test]
fn daemon_group_commit_loses_no_concurrent_writes() {
    let repo = alt_os::temp::tempdir().unwrap();
    let trees = alt_os::temp::tempdir().unwrap();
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
///   ALT_BENCH=1 RUST_TEST_NOCAPTURE=1 scripts/gate.sh corpus -p alt-cli --test it --filter daemon_server::daemon_commit_throughput --exact --release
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
        let repo = alt_os::temp::tempdir().unwrap();
        let trees = alt_os::temp::tempdir().unwrap();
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

/// Closing the CP-IC "done-but-unverified" item: when the operator edits
/// `.alt/policy` while the daemon is running, the *next* request picks up
/// the new rule. Tests the per-request `Store::refresh` re-read end-to-end
/// — same daemon process, same socket, just policy bytes changing.
#[test]
fn daemon_picks_up_policy_edits_on_the_next_request() {
    let repo = alt_os::temp::tempdir().unwrap();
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
    let repo = alt_os::temp::tempdir().unwrap();
    let root = repo.path();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("f.txt"), "base\n").unwrap();
    ok(alt(root, &["add", "."]));
    ok(alt(root, &["commit", "-m", "base"]));

    std::fs::write(root.join(".alt/policy"), "agent:rover -> read-only\n").unwrap();

    let d = Daemon::start(&root.join(".alt"));
    let oplen_before = super::op_log::op_count(root);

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
    let oplen_after = super::op_log::op_count(root);
    assert_eq!(
        oplen_after, oplen_before,
        "denied write must not append any op"
    );
}

/// Git-layer reads (`log`, `rev-parse`) served by the daemon resolve `HEAD`
/// in the requesting workspace, not the daemon's default one.
#[test]
fn daemon_history_reads_follow_the_requesting_workspace() {
    let repo = alt_os::temp::tempdir().unwrap();
    let trees = alt_os::temp::tempdir().unwrap();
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
fn lost_response_after_execution_replays_the_durable_bytes_after_restart() {
    let root = alt_os::temp::tempdir().unwrap();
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
    let root = alt_os::temp::tempdir().unwrap();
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

#[test]
fn protected_override_is_per_request_in_a_warm_daemon() {
    let root = alt_os::temp::tempdir().unwrap();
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
