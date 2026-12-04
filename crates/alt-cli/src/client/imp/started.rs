//! The daemon this process starts, and whether it comes to answer.

use std::io::PipeReader;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::daemon_meta::{self, Came, Daemon, Greeted, Halted};

/// Whether a daemon this process started was gone at once with none
/// answering in its place.
pub(super) fn cannot_start() -> bool {
    CANNOT_START.load(Ordering::Relaxed)
}

/// Starts the daemon of `alt_dir` and waits for it to say on `sock` that
/// it is this program's own: for as long as it has spent less of the
/// processor than a daemon is given to start ([`daemon_meta::Patience`]).
/// It tells that it listens on a pipe it is handed. One that answers in
/// its place and says anything else, or hangs up, is not waited for; nor
/// is the place, once the daemon started here is gone and nothing
/// listens.
pub(super) fn started(alt_dir: &Path, sock: &Path) -> Option<UnixStream> {
    let (mut said, child) = spawn_daemon(alt_dir)?;
    let process = child.id();
    let patience = daemon_meta::Patience::started(process);
    // a daemon of a build that tells nothing on the pipe listens once it
    // wrote its meta
    let listens = || daemon_meta::process(alt_dir) == Some(process);
    match daemon_meta::awaited(&mut said, &patience, listens) {
        Came::Ready => match daemon_meta::greet_started(sock, process) {
            Greeted::Ours(stream) => Some(stream),
            _ => None,
        },
        Came::Spent => None,
        // one that found a daemon there before it is gone at once
        Came::Gone => match daemon_meta::greet(sock, super::STARTS_WITHIN) {
            Greeted::Ours(stream) => Some(stream),
            Greeted::Other | Greeted::Mute => None,
            Greeted::Silent => {
                say_ended(alt_dir, "ended as it started");
                CANNOT_START.store(true, Ordering::Relaxed);
                None
            }
        },
    }
}

/// What became of a daemon that listened in the way of this program's
/// own.
pub(super) enum Way {
    /// nothing listens there now
    Clear,
    /// so, because this program's own daemon, the process named, said
    /// nothing of what it is and was stopped
    Cleared(u32),
    /// one listens there and stays: the command runs without a daemon
    Held,
}

fn say(of_the_mute: &str) {
    let said = format!(
        "warning: the daemon of this repository did not say what it is within {} seconds: \
         {of_the_mute}\n",
        super::STARTS_WITHIN.as_secs()
    );
    let _ = crate::diagnostics::emit(said.as_bytes());
}

/// Says why the command is run without a daemon where the one of
/// another build that listens, the process `named`, has not made way.
fn say_of_another(named: u32, why: &str) {
    let said = format!(
        "warning: process {named}, the daemon of this repository, is another build's and {why}: \
         the command is run without a daemon\n"
    );
    let _ = crate::diagnostics::emit(said.as_bytes());
}

const SUSPENDED: &str = "is stopped by a signal, to end once it is continued";

const FULL: &str = "what listens in its place takes no connection, its queue being full, and is \
                    left alone";

/// Has the daemon that listens on `sock` stop where `daemon.meta` says
/// it is `running` as another build's, or as this program's own that
/// was `mute` when asked what it is: the process the meta names, where
/// it is the one that listens. Any other that listens is left alone.
/// What came of a mute one is said, here or once another is started.
pub(super) fn make_way(alt_dir: &Path, sock: &Path, running: &Daemon, mute: bool) -> Way {
    let named = match running {
        Daemon::Other(named) => Some(*named),
        Daemon::Ours if mute => daemon_meta::process(alt_dir),
        _ => None,
    };
    let Some(named) = named else {
        // one that takes no connection listens all the same
        return match daemon_meta::reach(sock) {
            daemon_meta::Reached::Nobody => Way::Clear,
            _ => Way::Held,
        };
    };
    let why = match daemon_meta::halt(sock, named, daemon_meta::GUARD) {
        Halted::Stopped if mute => return Way::Cleared(named),
        // gone of itself, or stopped as another build's is, without a word
        Halted::Gone | Halted::Stopped => return Way::Clear,
        Halted::Another | Halted::Denied | Halted::Full if !mute => return Way::Held,
        Halted::Another => {
            say("another process listens in its place and is left alone");
            return Way::Held;
        }
        Halted::Denied => {
            say(&format!(
                "there is no permission to send process {named} a signal"
            ));
            return Way::Held;
        }
        Halted::Full => {
            say(FULL);
            return Way::Held;
        }
        Halted::Stays => "was sent SIGTERM and has not stopped".to_owned(),
        Halted::Suspended => SUSPENDED.to_owned(),
        Halted::Lingers(holders) => format!(
            "was stopped, and what it listened with is still held by {}",
            daemon_meta::held_by(&holders)
        ),
        Halted::Unwatched(why) => {
            format!("was sent SIGTERM, and its end could not be waited for: {why}")
        }
    };
    match mute {
        true => say(&format!("process {named} {why}")),
        false => say_of_another(named, &why),
    }
    Way::Held
}

/// Says what came of stopping the mute daemon `stopped`, now that
/// another was to be `started` in its place.
pub(super) fn say_cleared(stopped: u32, started: bool) {
    match started {
        true => say(&format!(
            "process {stopped} was stopped and another started"
        )),
        false => say(&format!(
            "process {stopped} was stopped, and no other could be started"
        )),
    }
}

/// Says, once in this process, that the daemon of the repository under
/// `alt_dir` ended `how`, and where it said why.
pub(super) fn say_ended(alt_dir: &Path, how: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    // one whose end its log tells of, or that a command asked to end, is
    // not gone unawares
    let told = daemon_meta::process(alt_dir).is_some_and(|d| crate::daemon_log::ended(alt_dir, d));
    if told || SAID.swap(true, Ordering::Relaxed) {
        return;
    }
    let log = crate::daemon_log::path(alt_dir);
    let said = format!(
        "warning: the daemon of this repository {how}; what it said of it is in {}\n",
        log.display()
    );
    let _ = crate::diagnostics::emit(said.as_bytes());
}

/// A daemon this process started was gone at once and none answered
/// in its place: this process starts no other.
static CANNOT_START: AtomicBool = AtomicBool::new(false);

/// The bytes the path of a socket has room for in its address, the
/// byte that ends it among them.
pub(super) const SOCKET_PATH_MAX: usize = if cfg!(target_os = "linux") { 108 } else { 104 };

/// Spawns `altd <alt-dir>` detached as a background daemon. `altd` sits next
/// to the running `alt` binary. `None` if it can't be located or spawned.
/// With it, the end of the pipe it tells on that it listens.
fn spawn_daemon(alt_dir: &Path) -> Option<(PipeReader, std::process::Child)> {
    let altd = std::env::current_exe().ok()?.with_file_name("altd");
    let (said, tell) = std::io::pipe().ok()?;
    let mut command = Command::new(altd);
    command
        .arg(alt_dir)
        .env(daemon_meta::READY, tell.as_raw_fd().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    alt_os::process::hand_down(&mut command, tell.as_raw_fd());
    let child = command.spawn().ok()?;
    // the pipe ends once the daemon holds it no more
    drop(tell);
    Some((said, child))
}
