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

mod far;
mod full;
mod gone;
mod halted;
mod handed;
mod mute;
#[cfg(target_os = "linux")]
mod old_kernel;
mod queued;
#[cfg(target_os = "linux")]
mod refused;
mod slow;
mod stopped;
mod taken_over;
#[cfg(target_os = "linux")]
mod traced;
mod twice;

use crate::scene;
use scene::{Scene, sleeper};

/// A directory of `scene` with this build's `alt` in it and, for its
/// `altd`, a script of `lines`, which is given the directory of the
/// store. The script notes its process in the scene first.
fn programs(scene: &Scene, lines: &str) -> PathBuf {
    let bin = scene.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    crate::copy_program(Path::new(env!("CARGO_BIN_EXE_alt")), &bin.join("alt"));
    let noted = format!("echo $$ >> '{}'", scene.notes().display());
    crate::write_program(&bin.join("altd"), &format!("#!/bin/sh\n{noted}\n{lines}\n"));
    bin
}

/// An `altd` that says it was started, and is gone once another daemon
/// listens, as one is that finds a daemon there before it. It waits for
/// that half a minute at most.
const GIVES_WAY: &str = ": > \"$1/spawned\"\n\
                         i=0\n\
                         while [ ! -e \"$1/listening\" ] && [ $i -lt 3000 ]; do\n\
                         \x20 sleep 0.01; i=$((i + 1))\n\
                         done\n\
                         exit 0";

/// A directory with this build's `alt` and `altd` in it.
fn real_programs(scene: &Scene) -> PathBuf {
    let bin = scene.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    for program in [env!("CARGO_BIN_EXE_alt"), env!("CARGO_BIN_EXE_altd")] {
        let program = Path::new(program);
        crate::copy_program(program, &bin.join(program.file_name().unwrap()));
    }
    bin
}

/// Runs the `alt` of `bin` in `repo`, by its daemon where it has one.
fn through_daemon(bin: &Path, repo: &Path, args: &[&str]) -> Output {
    let mut alt = crate::alt_at(bin.join("alt"));
    alt.current_dir(repo).env_remove("LOCPATH").args(args);
    alt.output().unwrap()
}

/// What a daemon that is this process and the `altd` of `bin`, serving
/// `alt_dir`, says of itself: the clients of `bin` take it for their own.
fn declared(bin: &Path, alt_dir: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    let served = std::fs::metadata(alt_dir).unwrap();
    let file = std::fs::metadata(bin.join("altd")).unwrap();
    let since = file
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH);
    format!(
        "{}\n{}\n{}\n{}\n{SYNCED_MARKERS} {CALLER_SIGNING} {EXACT_STATS}\n\n{} {} {}\n",
        std::process::id(),
        bin.join("altd").display(),
        since.unwrap().as_nanos(),
        file.len(),
        served.dev(),
        served.ino(),
        alt_dir.display()
    )
}

/// Writes that as the meta of the daemon of `alt_dir`.
fn claim(bin: &Path, alt_dir: &Path) {
    std::fs::write(alt_dir.join("daemon.meta.tmp"), declared(bin, alt_dir)).unwrap();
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

/// Tells what waits for a connection on the socket of `alt_dir` that
/// the test has its answer, and wakes it with a connection: it takes no
/// other from then on.
fn wake(alt_dir: &Path) {
    std::fs::write(alt_dir.join("answered"), "").unwrap();
    // one that already stopped listening refuses it
    drop(UnixStream::connect(alt_dir.join("daemon.sock")));
}

/// The next connection on `listener`; none once the test has its
/// answer ([`wake`]). Asked before the wait as well: a listener bound
/// after the test woke what waited is not woken.
fn next(listener: &UnixListener, alt_dir: &Path) -> Option<UnixStream> {
    let answered = || alt_dir.join("answered").exists();
    if answered() {
        return None;
    }
    let (client, _) = listener.accept().unwrap();
    (!answered()).then_some(client)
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
    let other = sleeper();
    waits_for_the_one_that_listens(Some(other.id()));
}

/// A client whose own daemon gives way is answered by the daemon that
/// listens in its place and says later which it is; `left` is the live
/// process a meta of another build names, where one is left there.
fn waits_for_the_one_that_listens(left: Option<u32>) {
    let dir = Scene::new();
    let alt_dir = repo(&dir.path().join("r"));
    if let Some(process) = left {
        let meta = format!("{process}\n/another/altd\n1\n1\n\n\n");
        std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    }
    // this client's daemon is gone once another listens, as one is
    // that finds a daemon there before it
    let bin = programs(&dir, GIVES_WAY);
    let other = std::thread::scope(|scope| {
        let other = scope.spawn(|| {
            wait_for(&alt_dir.join("spawned"));
            let listener = UnixListener::bind(alt_dir.join("daemon.sock")).unwrap();
            std::fs::write(alt_dir.join("listening"), "").unwrap();
            // the other daemon listens before it says which it is
            std::thread::sleep(Duration::from_millis(400));
            claim(&bin, &alt_dir);
            // a client may have connected and gone before it knew
            while let Some(mut client) = next(&listener, &alt_dir) {
                let Some(frame) = asked(&mut client, &declared(&bin, &alt_dir)) else {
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
        wake(&alt_dir);
        assert_eq!(
            String::from_utf8_lossy(&said.stdout),
            "answered by the daemon\n"
        );
        other.join().unwrap()
    });
    assert_eq!(other, ["rev-parse", "HEAD"]);
    dir.ended();
}

#[test]
fn a_daemon_that_cannot_start_is_started_once_while_a_write_waits() {
    let dir = Scene::new();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(&dir, "echo started >> \"$1/starts\"\nexit 1");
    std::fs::write(root.join("b"), "b\n").unwrap();
    // a daemon takes the request and is gone without an answer
    let listener = UnixListener::bind(alt_dir.join("daemon.sock")).unwrap();
    claim(&bin, &alt_dir);
    let started = Instant::now();
    let said = std::thread::scope(|scope| {
        scope.spawn(|| {
            while let Some(mut client) = next(&listener, &alt_dir) {
                // one that asked what the daemon is and went may come first
                if asked(&mut client, &declared(&bin, &alt_dir)).is_some() {
                    break;
                }
            }
            drop(listener);
            std::fs::remove_file(alt_dir.join("daemon.sock")).unwrap();
        });
        let said = through_daemon(&bin, &root, &["add", "b"]);
        wake(&alt_dir);
        said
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
    dir.ended();
}
