//! The `altd-server` a test talks to: started on a port of its own with
//! a directory of its own for what it keeps for a while, and killed with
//! the test.

use alt_os::process::{Child, Command, Stdio};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub(crate) struct Server {
    pub(crate) child: Child,
    pub(crate) addr: String,
    /// the lines of its stderr after the bind line, as it writes them
    lines: Receiver<String>,
    /// what of them was read
    log: String,
    // what the server keeps while it takes a push, which a server killed
    // with a request just answered leaves behind
    _temporary: alt_os::temp::TempDir,
}

/// How long a test waits for a line it wants of a server's log.
const WITHIN: Duration = Duration::from_secs(60);

impl Server {
    /// What the server wrote to stderr since the bind line, read as it is
    /// written until `done` holds of it: a line the server writes after an
    /// answer is waited for, not looked for within some time. Fails, with
    /// what was read, where the server ends or `WITHIN` passes first.
    pub(crate) fn log_until(&mut self, done: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + WITHIN;
        loop {
            if done(&self.log) {
                return self.log.clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => self.log.push_str(&line),
                Err(RecvTimeoutError::Timeout) => {
                    panic!(
                        "altd-server wrote no such line in {WITHIN:?}; it wrote: {}",
                        self.log
                    )
                }
                Err(RecvTimeoutError::Disconnected) => {
                    panic!(
                        "altd-server ended before it wrote such a line; it wrote: {}",
                        self.log
                    )
                }
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Spawn `altd-server` on a kernel-chosen port and wait until it logs
/// the bind address — that's the handshake telling the test the server
/// is actually ready to accept the next request. Single-repo mode.
pub(crate) fn spawn_server(repo_dir: &Path) -> Server {
    spawn_server_with_env(&[("ALT_SERVER_REPO", repo_dir.to_str().unwrap())])
}

pub(crate) fn spawn_server_with_env(env: &[(&str, &str)]) -> Server {
    let mut cmd = crate::apart_command(env!("CARGO_BIN_EXE_altd-server"));
    cmd.args(["--bind", "127.0.0.1:0"]);
    for (k, v) in env {
        cmd.env(k, v);
    }
    listening(cmd)
}

/// The server `cmd` starts, once it listens: `cmd` runs `altd-server`
/// with `--bind 127.0.0.1:0`, directly or through a program that execs it.
pub(crate) fn listening(mut cmd: Command) -> Server {
    let temporary = alt_os::temp::tempdir().unwrap();
    cmd.env("TMPDIR", temporary.path())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn altd-server");
    let mut reader = BufReader::new(child.stderr.take().expect("server stderr"));
    let mut said = String::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    let addr = loop {
        let before = said.len();
        if (&mut reader).take(1 << 16).read_line(&mut said).unwrap() == 0 {
            let ended = child.wait();
            panic!("altd-server ended before it listened ({ended:?}), having said: {said}");
        }
        if let Some((_, after)) = said[before..].split_once("listening on ") {
            break after.split_whitespace().next().unwrap().to_owned();
        }
        if Instant::now() > deadline || said.len() > 1 << 20 {
            panic!("altd-server never logged its listening address, having said: {said}");
        }
    };
    let (send, lines) = channel();
    // the reader ends where the server does and its stderr closes
    std::thread::spawn(move || {
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
            if send.send(std::mem::take(&mut line)).is_err() {
                return;
            }
        }
    });
    Server {
        child,
        addr,
        lines,
        log: String::new(),
        _temporary: temporary,
    }
}

/// How many pushes the access log `log` has a line of.
pub(crate) fn pushed(log: &str) -> usize {
    let lines = log.lines().filter(|l| l.starts_with('{'));
    lines
        .filter(|l| l.contains("\"path\":\"/git-receive-pack\""))
        .count()
}
