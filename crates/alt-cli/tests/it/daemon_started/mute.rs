//! This program's own daemon, as its meta has it, that listens and
//! answers nothing.

use super::*;

/// A process that listens at `sock` and answers nothing, once it does.
fn mute(sock: &Path) -> std::process::Child {
    let listens = "import socket, sys, time\n\
                   s = socket.socket(socket.AF_UNIX)\n\
                   s.bind(sys.argv[1])\n\
                   s.listen(8)\n\
                   open(sys.argv[1] + '.up', 'w').close()\n\
                   time.sleep(600)\n";
    let child = std::process::Command::new("python3")
        .args(["-c", listens])
        .arg(sock)
        .spawn()
        .unwrap();
    wait_for(&sock.with_extension("sock.up"));
    child
}

const UNANSWERED: &str = "warning: the daemon of this repository did not say what it is within 5 \
                          seconds: ";

/// This program's own daemon, as its meta has it, listens and answers
/// nothing: the first command waits out the time a daemon has, stops it
/// and says so; the next finds it gone and waits for nothing.
#[test]
fn a_daemon_of_this_program_that_answers_nothing_is_stopped_by_the_command_that_waited() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(dir.path(), "exit 1");
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut stuck = mute(&alt_dir.join("daemon.sock"));
    let declared =
        declared(&bin).replacen(&std::process::id().to_string(), &stuck.id().to_string(), 1);
    std::fs::write(alt_dir.join("daemon.meta"), declared).unwrap();
    let timed = || {
        let began = Instant::now();
        let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
        (said, began.elapsed())
    };
    let (said, took) = timed();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    let told = String::from_utf8_lossy(&said.stderr).into_owned();
    let stopped = format!(
        "{UNANSWERED}process {} is stopped and another started\n",
        stuck.id()
    );
    assert!(told.contains(&stopped), "{told}");
    assert!(took >= Duration::from_secs(5), "{took:?}");
    // ended by the signal, not by this test
    assert!(!stuck.wait().unwrap().success());
    let (said, took) = timed();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert!(!String::from_utf8_lossy(&said.stderr).contains("warning: "));
}

/// The meta names a process that is not the one which listens: none is
/// stopped, and the command says why it ran without a daemon.
#[test]
fn a_process_that_listens_in_the_place_of_this_programs_daemon_is_left_alone() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(dir.path(), "exit 1");
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut listens = mute(&alt_dir.join("daemon.sock"));
    let mut named = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let declared =
        declared(&bin).replacen(&std::process::id().to_string(), &named.id().to_string(), 1);
    std::fs::write(alt_dir.join("daemon.meta"), declared).unwrap();
    let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    let told = String::from_utf8_lossy(&said.stderr).into_owned();
    let left = format!("{UNANSWERED}another process listens in its place and is left alone\n");
    assert!(told.contains(&left), "{told}");
    for process in [&mut listens, &mut named] {
        assert!(process.try_wait().unwrap().is_none());
        process.kill().unwrap();
        process.wait().unwrap();
    }
}
