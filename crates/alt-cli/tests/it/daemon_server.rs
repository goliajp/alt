//! `altd`: the daemon holds one open store and serves commands over a Unix
//! socket. These drive it directly over the wire (the CLI client is tested separately), and
//! check the property that makes it correct: coherence with direct `alt`
//! invocations — the daemon refreshes per request, so it never serves a stale
//! read, and its own writes are visible to outside processes.

use alt_os::process::Child;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, Instant};

use alt_cli::daemon::{self, Request, Response};

mod concurrent;
mod keyed;
mod policy;
mod stress;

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
    let repo = crate::scene::Scene::new();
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
    let repo = crate::scene::Scene::new();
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
