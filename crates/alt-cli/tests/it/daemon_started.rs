//! Starting a daemon beside others that start one: a client whose own
//! daemon gives way to another's waits for that one, and a client whose
//! daemon cannot start does not start it over and over.

use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, Instant};

use alt_cli::daemon::{Request, Response, read_frame, write_frame};
use alt_cli::daemon_meta::{CALLER_SIGNING, EXACT_STATS, HELLO, SYNCED_MARKERS};

use crate::like_git::{alt, ok};

mod mute;

/// A directory with this build's `alt` in it and, for its `altd`, a
/// script of `lines`, which is given the directory of the store.
fn programs(dir: &Path, lines: &str) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    crate::copy_program(Path::new(env!("CARGO_BIN_EXE_alt")), &bin.join("alt"));
    crate::write_program(&bin.join("altd"), &format!("#!/bin/sh\n{lines}\n"));
    bin
}

/// Runs the `alt` of `bin` in `repo`, by its daemon where it has one.
fn through_daemon(bin: &Path, repo: &Path, args: &[&str]) -> Output {
    let mut alt = crate::alt_at(bin.join("alt"));
    alt.current_dir(repo).env_remove("LOCPATH").args(args);
    alt.output().unwrap()
}

/// What a daemon that is this process and the `altd` of `bin` says of
/// itself: the clients of `bin` take it for their own.
fn declared(bin: &Path) -> String {
    let file = std::fs::metadata(bin.join("altd")).unwrap();
    let since = file
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH);
    format!(
        "{}\n{}\n{}\n{}\n{SYNCED_MARKERS} {CALLER_SIGNING} {EXACT_STATS}\n\n",
        std::process::id(),
        bin.join("altd").display(),
        since.unwrap().as_nanos(),
        file.len()
    )
}

/// Writes that as the meta of the daemon of `alt_dir`.
fn claim(bin: &Path, alt_dir: &Path) {
    std::fs::write(alt_dir.join("daemon.meta.tmp"), declared(bin)).unwrap();
    let meta = alt_dir.join("daemon.meta");
    std::fs::rename(alt_dir.join("daemon.meta.tmp"), meta).unwrap();
}

/// The frame of the request `client` sends, told first that the daemon
/// says `said` of itself where it asks; none where it hangs up.
fn asked(client: &mut UnixStream, said: &str) -> Option<Vec<u8>> {
    let frame = read_frame(client).ok()?;
    if frame != HELLO {
        return Some(frame);
    }
    write_frame(client, said.as_bytes()).ok()?;
    read_frame(client).ok()
}

fn repo(root: &Path) -> PathBuf {
    std::fs::create_dir_all(root).unwrap();
    ok(alt(root, &["init", "."]));
    std::fs::write(root.join("a"), "a\n").unwrap();
    ok(alt(root, &["add", "a"]));
    ok(alt(root, &["commit", "-m", "c1"]));
    root.join(".alt")
}

fn wait_for(file: &Path) {
    let until = Instant::now() + Duration::from_secs(30);
    while !file.exists() {
        assert!(Instant::now() < until, "{} never came", file.display());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_client_whose_daemon_gave_way_waits_for_the_one_that_listens() {
    waits_for_the_one_that_listens(None);
}

/// The meta of a daemon of another build that is no more, whose process
/// number something else has by now, is still there when the daemon that
/// listens has yet to write its own: the client waits for that all the
/// same, and does not run the command itself.
#[test]
fn a_meta_left_by_a_daemon_that_is_gone_is_not_taken_for_that_of_the_one_that_listens() {
    let mut other = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    waits_for_the_one_that_listens(Some(other.id()));
    other.kill().unwrap();
    other.wait().unwrap();
}

/// A client whose own daemon gives way is answered by the daemon that
/// listens in its place and says later which it is; `left` is the live
/// process a meta of another build names, where one is left there.
fn waits_for_the_one_that_listens(left: Option<u32>) {
    let dir = alt_os::temp::tempdir().unwrap();
    let alt_dir = repo(&dir.path().join("r"));
    if let Some(process) = left {
        let meta = format!("{process}\n/another/altd\n1\n1\n\n\n");
        std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    }
    // this client's daemon is gone once another listens, as one is
    // that finds a daemon there before it
    let bin = programs(
        dir.path(),
        ": > \"$1/spawned\"\nwhile [ ! -e \"$1/listening\" ]; do sleep 0.01; done\nexit 0",
    );
    let other = std::thread::scope(|scope| {
        let other = scope.spawn(|| {
            wait_for(&alt_dir.join("spawned"));
            let listener = UnixListener::bind(alt_dir.join("daemon.sock")).unwrap();
            std::fs::write(alt_dir.join("listening"), "").unwrap();
            // the other daemon listens before it says which it is
            std::thread::sleep(Duration::from_millis(400));
            claim(&bin, &alt_dir);
            // a client may have connected and gone before it knew; one
            // that never asks is not waited for without end
            listener.set_nonblocking(true).unwrap();
            let until = Instant::now() + Duration::from_secs(20);
            while Instant::now() < until {
                let Ok((mut client, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                client.set_nonblocking(false).unwrap();
                let Some(frame) = asked(&mut client, &declared(&bin)) else {
                    continue;
                };
                let request = Request::decode(&frame).unwrap();
                let answer = Response {
                    exit_code: 0,
                    stdout: b"answered by the daemon\n".to_vec(),
                    stderr: Vec::new(),
                };
                write_frame(&mut client, &answer.encode()).unwrap();
                return request.args;
            }
            Vec::new()
        });
        let said = through_daemon(&bin, &dir.path().join("r"), &["rev-parse", "HEAD"]);
        assert_eq!(
            String::from_utf8_lossy(&said.stdout),
            "answered by the daemon\n"
        );
        other.join().unwrap()
    });
    assert_eq!(other, ["rev-parse", "HEAD"]);
}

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
    let (said, took) = std::thread::scope(|scope| {
        scope.spawn(|| {
            wait_for(&alt_dir.join("spawned"));
            let listener = UnixListener::bind(alt_dir.join("daemon.sock")).unwrap();
            // it declares nothing this build needs of a daemon, in its
            // meta and to each client that asks
            let meta = format!("{}\n/another/altd\n1\n1\n\n\n", other.id());
            std::fs::write(alt_dir.join("daemon.meta"), &meta).unwrap();
            std::fs::write(alt_dir.join("listening"), "").unwrap();
            listener.set_nonblocking(true).unwrap();
            while !alt_dir.join("answered").exists() {
                let Ok((mut client, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                client.set_nonblocking(false).unwrap();
                drop(asked(&mut client, &meta));
            }
            drop(listener);
        });
        let started = Instant::now();
        let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
        let took = started.elapsed();
        std::fs::write(alt_dir.join("answered"), "").unwrap();
        (said, took)
    });
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    // a client that waited for the daemon to become its own waited five
    // seconds before it ran the command
    assert!(took < Duration::from_secs(5), "{took:?}");
}

/// The daemon that listens where this client's own gave way is gone
/// before it says which it is, and the meta of a daemon of another build
/// is still there from before: the client runs the command itself then,
/// and does not wait out the time for a meta nobody will write.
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
    let (said, took) = std::thread::scope(|scope| {
        scope.spawn(|| {
            wait_for(&alt_dir.join("spawned"));
            let listener = UnixListener::bind(alt_dir.join("daemon.sock")).unwrap();
            std::fs::write(alt_dir.join("listening"), "").unwrap();
            // long enough for the client to find it listening
            std::thread::sleep(Duration::from_millis(400));
            drop(listener);
        });
        let started = Instant::now();
        let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
        (said, started.elapsed())
    });
    left.kill().unwrap();
    left.wait().unwrap();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_daemon_that_cannot_start_is_started_once_while_a_write_waits() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(dir.path(), "echo started >> \"$1/starts\"\nexit 1");
    std::fs::write(root.join("b"), "b\n").unwrap();
    // a daemon takes the request and is gone without an answer
    let listener = UnixListener::bind(alt_dir.join("daemon.sock")).unwrap();
    claim(&bin, &alt_dir);
    let started = Instant::now();
    let said = std::thread::scope(|scope| {
        scope.spawn(|| {
            // a client that never asks is not waited for without end
            listener.set_nonblocking(true).unwrap();
            let until = Instant::now() + Duration::from_secs(20);
            while Instant::now() < until {
                let Ok((mut client, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                client.set_nonblocking(false).unwrap();
                // one that asked what the daemon is and went may come first
                if asked(&mut client, &declared(&bin)).is_some() {
                    break;
                }
            }
            drop(listener);
            std::fs::remove_file(alt_dir.join("daemon.sock")).unwrap();
        });
        through_daemon(&bin, &root, &["add", "b"])
    });
    // the write was sent, so it is neither done here nor said to be done
    assert!(!said.status.success());
    assert!(
        started.elapsed() >= Duration::from_secs(9),
        "{:?}",
        started.elapsed()
    );
    let starts = std::fs::read_to_string(alt_dir.join("starts")).unwrap();
    assert_eq!(starts, "started\n");
    assert_eq!(ok(alt(&root, &["diff", "--cached", "--name-only"])), "");
}
