//! A process that listens where the daemon would and takes no connection,
//! with its queue full. On Linux a connection made the usual way to such
//! a queue waits, with no end, for room; a client and `altd` take it for
//! a daemon that does not answer, and neither waits nor takes its place.
//! On macOS such a connection is refused at once, as where nothing
//! listens, and the two cannot be told apart.

use super::mute::{STARTED, listening, starts};
use super::scene::Kept;
use super::*;

/// Listens at `sock` with a queue of one, and fills it: what connects
/// after it is not taken in. It holds on for ten minutes at most.
fn full(scene: &Scene, sock: &Path) -> Kept {
    let fills = "s.listen(1)\n\
                 queued = []\n\
                 while len(queued) < 64:\n\
                 \x20   c = socket.socket(socket.AF_UNIX)\n\
                 \x20   c.setblocking(False)\n\
                 \x20   try: c.connect(sys.argv[1])\n\
                 \x20   except OSError: break\n\
                 \x20   queued.append(c)\n\
                 open(sys.argv[1] + '.full', 'w').close()\n\
                 time.sleep(600)";
    let listens = listening(scene, sock, fills);
    wait_for(&sock.with_extension("sock.full"));
    listens
}

/// What `command` gave, where it was done within a minute; it is ended
/// and the test fails where it was not.
fn bounded(command: &mut std::process::Command) -> Output {
    use std::process::Stdio;
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut running = Kept(command.spawn().unwrap());
    let until = Instant::now() + Duration::from_secs(60);
    while running.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until, "it waited on past a minute");
        std::thread::sleep(Duration::from_millis(20));
    }
    let read = |pipe: &mut dyn std::io::Read| {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).unwrap();
        bytes
    };
    Output {
        status: running.wait().unwrap(),
        stdout: read(running.stdout.as_mut().unwrap()),
        stderr: read(running.stderr.as_mut().unwrap()),
    }
}

/// What runs `args` in `root` by the `alt` of `bin`.
fn command(bin: &Path, root: &Path, args: &[&str]) -> std::process::Command {
    let mut alt = crate::alt_at(bin.join("alt"));
    alt.current_dir(root).env_remove("LOCPATH").args(args);
    alt
}

/// This program's own daemon, as its meta has it, listens with a queue
/// that is full: the command does not wait for it, sends it no signal,
/// says why it ran without a daemon, and starts none in its place.
#[test]
fn a_daemon_of_this_program_whose_queue_is_full_is_not_waited_for_nor_stopped() {
    let dir = Scene::new();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(&dir, STARTED);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut held = full(&dir, &alt_dir.join("daemon.sock"));
    let meta = declared(&bin).replacen(&std::process::id().to_string(), &held.id().to_string(), 1);
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    let said = bounded(&mut command(&bin, &root, &["rev-parse", "HEAD"]));
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    let told = String::from_utf8_lossy(&said.stderr).into_owned();
    assert!(held.try_wait().unwrap().is_none());
    if cfg!(target_os = "linux") {
        let full = "warning: the daemon of this repository did not say what it is within 5 \
                    seconds: what listens in its place takes no connection, its queue being \
                    full, and is left alone\n";
        assert_eq!(told, full);
        assert_eq!(starts(&alt_dir), 0);
    } else {
        // refused, as where nothing listens: one is started
        assert_eq!(starts(&alt_dir), 1, "{told}");
    }
    held.kill().unwrap();
    held.wait().unwrap();
    dir.ended();
}

/// A process that left no meta listens with a queue that is full: the
/// command does not wait for it, and starts no daemon in its place.
#[test]
fn a_process_whose_queue_is_full_is_not_waited_for_where_no_meta_tells_what_it_is() {
    let dir = Scene::new();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(&dir, STARTED);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut held = full(&dir, &alt_dir.join("daemon.sock"));
    let said = bounded(&mut command(&bin, &root, &["rev-parse", "HEAD"]));
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    let told = String::from_utf8_lossy(&said.stderr).into_owned();
    match cfg!(target_os = "linux") {
        true => assert_eq!((starts(&alt_dir), told.as_str()), (0, "")),
        false => assert_eq!(starts(&alt_dir), 1, "{told}"),
    }
    assert!(held.try_wait().unwrap().is_none());
    held.kill().unwrap();
    held.wait().unwrap();
    dir.ended();
}

/// `altd` started where a process listens with a queue that is full does
/// not wait for it, and does not take its place: it leaves the socket
/// file as it is and says why it does not start.
#[cfg(target_os = "linux")]
#[test]
fn altd_does_not_take_the_place_of_a_process_whose_queue_is_full() {
    use std::os::unix::fs::MetadataExt;
    let dir = Scene::new();
    let alt_dir = repo(&dir.path().join("r"));
    let sock = alt_dir.join("daemon.sock");
    let mut held = full(&dir, &sock);
    let listened = std::fs::metadata(&sock).unwrap().ino();
    let mut altd = std::process::Command::new(env!("CARGO_BIN_EXE_altd"));
    altd.arg(&alt_dir).env("ALT_DAEMON_IDLE_MS", "1000");
    let said = bounded(&mut altd);
    assert!(!said.status.success());
    assert_eq!(
        String::from_utf8_lossy(&said.stderr),
        "altd: a process listens for this repository and its queue is full\n"
    );
    assert_eq!(std::fs::metadata(&sock).unwrap().ino(), listened);
    assert!(!alt_dir.join("daemon.meta").exists());
    assert!(held.try_wait().unwrap().is_none());
    held.kill().unwrap();
    held.wait().unwrap();
    dir.ended();
}
