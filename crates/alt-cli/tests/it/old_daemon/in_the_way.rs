//! A daemon of another build that does not make way: sent SIGTERM it
//! goes on, or it is stopped by a signal and takes none until it is
//! continued. The command is run without a daemon and does what it was
//! to do, and says in a line why no daemon served it.

use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::{Child, Stdio};
use std::time::Duration;

use super::{ok, run};

const LISTENS_AT: &str = "ALT_TEST_LISTENS_AT";

/// Listens at the socket the variable names, deaf to SIGTERM, for as
/// long as it is let. Run by the tests beneath it in a process of its
/// own: the process that listens is the one a daemon's meta names.
#[test]
#[ignore = "run by the tests beneath it, in a process of its own"]
fn a_process_that_listens_and_does_not_end() {
    let Some(sock) = std::env::var_os(LISTENS_AT) else {
        return;
    };
    alt_os::sys::ignore_signal(alt_os::sys::SIGTERM);
    let _listens = UnixListener::bind(&sock).unwrap();
    std::fs::write(Path::new(&sock).with_extension("ready"), "").unwrap();
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

/// The process that listens, ended when this is dropped.
struct Listens(Child);

impl Drop for Listens {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A repository at `repo` with a change in its tree, and a process that
/// listens where its daemon would and that the meta names as a daemon
/// of another build.
fn in_the_way(repo: &Path) -> Listens {
    let new = Path::new(env!("CARGO_BIN_EXE_alt"));
    ok(run(new, repo, &["init", "."], false));
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    ok(run(new, repo, &["add", "."], false));
    ok(run(new, repo, &["commit", "-m", "base"], false));
    std::fs::write(repo.join("a.txt"), "changed since\n").unwrap();
    let sock = repo.join(".alt/daemon.sock");
    let mut alone = std::process::Command::new(std::env::current_exe().unwrap());
    let named = "old_daemon::in_the_way::a_process_that_listens_and_does_not_end";
    alone.args(["--ignored", "--exact", named]);
    alone.env(LISTENS_AT, &sock).stdout(Stdio::null());
    let mut listens = Listens(alone.stderr(Stdio::null()).spawn().unwrap());
    while !sock.with_extension("ready").exists() {
        assert_eq!(listens.0.try_wait().unwrap(), None, "it does not listen");
        std::thread::sleep(Duration::from_millis(5));
    }
    let meta = format!("{}\n/another/build/altd\n1\n1\n", listens.0.id());
    std::fs::write(repo.join(".alt/daemon.meta"), meta).unwrap();
    listens
}

/// What `status` said beside its answer, which is the answer of a
/// command run by itself.
fn said_by_status(repo: &Path) -> String {
    let new = Path::new(env!("CARGO_BIN_EXE_alt"));
    let status = run(new, repo, &["status"], true);
    let said = String::from_utf8_lossy(&status.stderr).into_owned();
    let answer = ok(status);
    assert!(answer.contains("\tmodified:   a.txt\n"), "{answer}");
    said
}

#[test]
fn a_daemon_of_another_build_that_goes_on_is_told_of() {
    let root = alt_os::temp::tempdir().unwrap();
    let mut listens = in_the_way(root.path());
    let said = said_by_status(root.path());
    let told = format!(
        "warning: process {}, the daemon of this repository, is another build's and was sent SIGTERM and has not stopped: the command is run without a daemon\n",
        listens.0.id()
    );
    assert_eq!(said, told);
    assert_eq!(listens.0.try_wait().unwrap(), None);
}

#[test]
fn a_daemon_of_another_build_that_is_stopped_by_a_signal_is_told_of() {
    let root = alt_os::temp::tempdir().unwrap();
    let mut listens = in_the_way(root.path());
    let id = listens.0.id();
    alt_os::sys::kill(id as i32, alt_os::sys::SIGSTOP).unwrap();
    while !alt_os::process::suspended(id) {
        assert_eq!(listens.0.try_wait().unwrap(), None);
        std::thread::sleep(Duration::from_millis(5));
    }
    let said = said_by_status(root.path());
    let told = format!(
        "warning: process {id}, the daemon of this repository, is another build's and is stopped by a signal, to end once it is continued: the command is run without a daemon\n"
    );
    assert_eq!(said, told);
}
