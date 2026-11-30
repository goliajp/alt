//! This program's own daemon, as its meta has it, that listens and
//! answers nothing.

use super::*;

/// A process that listens at `sock` and answers nothing, once it does.
fn mute(sock: &Path) -> std::process::Child {
    listening(sock, "time.sleep(600)")
}

/// A process that listens at `sock`, takes no connection and `then`
/// goes on as that says.
fn listening(sock: &Path, then: &str) -> std::process::Child {
    let listens = format!(
        "import signal, socket, sys, time\n\
         s = socket.socket(socket.AF_UNIX)\n\
         s.bind(sys.argv[1])\n\
         s.listen(128)\n\
         open(sys.argv[1] + '.up', 'w').close()\n\
         {then}\n"
    );
    let child = std::process::Command::new("python3")
        .args(["-c", &listens])
        .arg(sock)
        .spawn()
        .unwrap();
    wait_for(&sock.with_extension("sock.up"));
    child
}

/// An `altd` that cannot start, and leaves a line for each time it was
/// started: a client starts one only where none listens in its way.
const STARTED: &str = "echo started >> \"$1/starts\"\nexit 1";

/// How many times the `altd` of [`STARTED`] was started.
fn starts(alt_dir: &Path) -> usize {
    let started = std::fs::read_to_string(alt_dir.join("starts"));
    started.map_or(0, |started| started.lines().count())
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
    let bin = programs(dir.path(), STARTED);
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
    // the daemon of these programs is one that cannot start
    let stopped = format!(
        "{UNANSWERED}process {} was stopped, and no other could be started\n",
        stuck.id()
    );
    // a process is gone once the one that started it has waited for it
    let ended = std::thread::spawn(move || stuck.wait().unwrap());
    let (said, took) = timed();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    let told = String::from_utf8_lossy(&said.stderr).into_owned();
    assert!(told.contains(&stopped), "{told}");
    // the time a daemon has to say what it is
    assert!(took >= Duration::from_secs(5), "{took:?}");
    // ended by the signal, not by this test
    assert!(!ended.join().unwrap().success());
    assert_eq!(starts(&alt_dir), 1);
    // the next finds none listening, and has nothing to wait for or
    // to say: it tries to start one, as the first did
    let (said, _) = timed();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    assert!(!String::from_utf8_lossy(&said.stderr).contains("warning: "));
    assert_eq!(starts(&alt_dir), 2);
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

/// The meta of the daemon of `bin` as the process `daemon` would write it.
fn claimed_by(bin: &Path, daemon: u32) -> String {
    declared(bin).replacen(&std::process::id().to_string(), &daemon.to_string(), 1)
}

/// Stopped, the daemon of this program is started in its place, and the
/// command that waited is the first it serves.
#[test]
fn a_daemon_is_started_in_the_place_of_one_that_answered_nothing() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    for program in [env!("CARGO_BIN_EXE_alt"), env!("CARGO_BIN_EXE_altd")] {
        let program = Path::new(program);
        crate::copy_program(program, &bin.join(program.file_name().unwrap()));
    }
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let mut stuck = mute(&alt_dir.join("daemon.sock"));
    std::fs::write(alt_dir.join("daemon.meta"), claimed_by(&bin, stuck.id())).unwrap();
    let started = format!(
        "{UNANSWERED}process {} was stopped and another started\n",
        stuck.id()
    );
    let ended = std::thread::spawn(move || stuck.wait().unwrap());
    let mut command = crate::alt_at(bin.join("alt"));
    command.current_dir(&root).env_remove("LOCPATH");
    command.env("ALT_DAEMON_IDLE_MS", "1000");
    let said = command.args(["rev-parse", "HEAD"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    let told = String::from_utf8_lossy(&said.stderr).into_owned();
    assert!(told.contains(&started), "{told}");
    assert!(!ended.join().unwrap().success());
}

/// How many connections the process `daemon`, which listens at `sock`
/// and is told to count them for the `round`th time, found waiting.
fn counted(sock: &Path, daemon: u32, round: usize) -> u32 {
    let told = std::process::Command::new("kill")
        .args(["-USR1", &daemon.to_string()])
        .status();
    assert!(told.unwrap().success());
    let counted = sock.with_extension(format!("sock.counted{round}"));
    wait_for(&counted);
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match std::fs::read_to_string(&counted).unwrap().parse::<u32>() {
            Ok(waiting) => return waiting,
            Err(_) => assert!(Instant::now() < until),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The wait for a daemon that was told to stop is over when the daemon
/// is: given an hour, it ends with the process, and not with the hour.
#[test]
fn the_wait_for_a_daemon_told_to_stop_ends_with_the_daemon_and_not_with_the_time_given() {
    use alt_cli::daemon_meta::{Halted, halt};
    let dir = alt_os::temp::tempdir().unwrap();
    let sock = dir.path().join("daemon.sock");
    let mut daemon = mute(&sock);
    let named = daemon.id();
    let ended = std::thread::spawn(move || daemon.wait().unwrap());
    let hour = Duration::from_secs(3600);
    assert_eq!(halt(&sock, named, hour), Halted::Stopped);
    assert!(!ended.join().unwrap().success());
}

/// A daemon that does not stop when told to: the command that waited
/// for it says so and runs by itself, as does the next, and each leaves
/// no more connections for the daemon to take than it made to ask.
#[test]
fn a_daemon_that_answers_nothing_and_does_not_stop_is_left_no_queue_of_connections() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(dir.path(), STARTED);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    let sock = alt_dir.join("daemon.sock");
    // told to count those that wait, it says how many and listens on
    let counts = "signal.signal(signal.SIGTERM, signal.SIG_IGN)\n\
                  signal.signal(signal.SIGUSR1, lambda *told: None)\n\
                  s.setblocking(False)\n\
                  for told in range(2):\n\
                  \x20   signal.pause()\n\
                  \x20   waiting = 0\n\
                  \x20   try:\n\
                  \x20       while True:\n\
                  \x20           s.accept()\n\
                  \x20           waiting += 1\n\
                  \x20   except BlockingIOError:\n\
                  \x20       open(sys.argv[1] + '.counted%d' % told, 'w').write(str(waiting))\n\
                  time.sleep(600)";
    let mut stuck = listening(&sock, counts);
    std::fs::write(alt_dir.join("daemon.meta"), claimed_by(&bin, stuck.id())).unwrap();
    let stays = format!(
        "{UNANSWERED}process {} was sent SIGTERM and has not stopped\n",
        stuck.id()
    );
    for round in 0..2 {
        let began = Instant::now();
        let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
        let took = began.elapsed();
        assert_eq!(String::from_utf8_lossy(&said.stdout), head);
        let told = String::from_utf8_lossy(&said.stderr).into_owned();
        assert!(told.contains(&stays), "{told}");
        // the time a daemon has to say what it is and the time to stop,
        // and none is started beside one that stays
        assert!(took >= Duration::from_secs(7), "{took:?}");
        assert_eq!(starts(&alt_dir), 0);
        assert!(stuck.try_wait().unwrap().is_none());
        // the one it was asked on, and the one its process was found by
        let waiting = counted(&sock, stuck.id(), round);
        assert!(waiting <= 2, "{waiting} connections left waiting");
    }
    stuck.kill().unwrap();
    stuck.wait().unwrap();
}

/// A daemon of another build, as the meta has it, where the process
/// the meta names is not the one that listens: no process is sent a
/// signal, and the command runs by itself.
#[test]
fn a_process_the_meta_of_another_build_names_is_sent_no_signal_where_it_does_not_listen() {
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
    let meta = format!("{}\n/another/altd\n1\n1\n\n\n", named.id());
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    // long enough for a signal to have ended it
    std::thread::sleep(Duration::from_millis(200));
    for process in [&mut listens, &mut named] {
        assert!(process.try_wait().unwrap().is_none());
        process.kill().unwrap();
        process.wait().unwrap();
    }
}

/// A daemon of another build whose own command still runs, and has not
/// asked what became of it: stopped, it is there to be sent a signal
/// and runs no more. The command that stopped it takes it for stopped,
/// and starts its own in its place; one it took to go on would be left
/// to listen, and none started.
#[test]
fn a_daemon_that_was_stopped_and_not_yet_asked_about_is_not_waited_for() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("r");
    let alt_dir = repo(&root);
    let bin = programs(dir.path(), STARTED);
    let head = ok(alt(&root, &["rev-parse", "HEAD"]));
    // this build's daemon, started from where it was built: not the
    // `altd` beside the `alt` of `bin`, and this test is what started it
    let mut other = std::process::Command::new(env!("CARGO_BIN_EXE_altd"))
        .arg(&alt_dir)
        .env("ALT_DAEMON_IDLE_MS", "60000")
        .spawn()
        .unwrap();
    wait_for(&alt_dir.join("daemon.meta"));
    let said = through_daemon(&bin, &root, &["rev-parse", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&said.stdout), head);
    assert_eq!(starts(&alt_dir), 1);
    assert!(!other.wait().unwrap().success());
}
