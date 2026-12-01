//! The daemon this process starts, and whether it comes to answer.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::daemon_meta::{self, Daemon, Greeted, Halted};

/// Whether a daemon this process started was gone at once with none
/// answering in its place.
pub(super) fn cannot_start() -> bool {
    CANNOT_START.load(Ordering::Relaxed)
}

/// Starts the daemon of `alt_dir` and waits for it to say on `sock` that
/// it is this program's own: no longer than a daemon is given to start.
/// One that answers in its place and says anything else, or hangs up,
/// is not waited for; nor is the place, once the daemon started here is
/// gone and nothing listens. `stopped` is the process that listened
/// there and was stopped to make way: a connection may still be taken
/// into its queue for a moment after it has ended, and is hung up on.
/// That is nobody answering, and no reason to give the place up.
pub(super) fn started(alt_dir: &Path, sock: &Path, stopped: Option<u32>) -> Option<UnixStream> {
    let mut child = spawn_daemon(alt_dir)?;
    let deadline = Instant::now() + super::STARTS_WITHIN;
    let mut gone = false;
    loop {
        // looked at before the socket: with the daemon gone and nothing
        // listening, none will
        gone = gone || !matches!(child.try_wait(), Ok(None));
        let left = deadline.saturating_duration_since(Instant::now());
        if !gone && !left.is_zero() && stopped.is_some() && queue_of(sock) == stopped {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        match daemon_meta::greet(sock, left) {
            Greeted::Ours(stream) => return Some(stream),
            Greeted::Other | Greeted::Mute => return None,
            Greeted::Silent if gone => {
                CANNOT_START.store(true, Ordering::Relaxed);
                return None;
            }
            Greeted::Silent if left.is_zero() => return None,
            Greeted::Silent => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

/// The process whose queue a connection to `sock` is taken into, where
/// one is.
fn queue_of(sock: &Path) -> Option<u32> {
    let taken = UnixStream::connect(sock).ok()?;
    alt_os::socket::peer_process(&taken).ok()
}

/// What became of a daemon that listened in the way of this program's
/// own.
pub(super) enum Way {
    /// nothing listens there now
    Clear,
    /// so, because the daemon of another build, the process named, was
    /// stopped
    Stopped(u32),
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
        return match UnixStream::connect(sock) {
            Ok(_) => Way::Held,
            Err(_) => Way::Clear,
        };
    };
    match (daemon_meta::halt(sock, named, Duration::from_secs(2)), mute) {
        (Halted::Stopped, true) => Way::Cleared(named),
        // gone of itself, or stopped as another build's is, without a word
        (Halted::Gone, _) => Way::Clear,
        (Halted::Stopped, false) => Way::Stopped(named),
        (Halted::Another, true) => {
            say("another process listens in its place and is left alone");
            Way::Held
        }
        (Halted::Stays, true) => {
            say(&format!(
                "process {named} was sent SIGTERM and has not stopped"
            ));
            Way::Held
        }
        (Halted::Denied, true) => {
            say(&format!(
                "there is no permission to send process {named} a signal"
            ));
            Way::Held
        }
        (Halted::Suspended, true) => {
            say(&format!("process {named} {SUSPENDED}"));
            Way::Held
        }
        (Halted::Suspended, false) => {
            say_of_another(named, SUSPENDED);
            Way::Held
        }
        (Halted::Stays, false) => {
            say_of_another(named, "was sent SIGTERM and has not stopped");
            Way::Held
        }
        (_, false) => Way::Held,
    }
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

/// A daemon this process started was gone at once and none answered
/// in its place: this process starts no other.
static CANNOT_START: AtomicBool = AtomicBool::new(false);

/// The bytes the path of a socket has room for in its address, the
/// byte that ends it among them.
pub(super) const SOCKET_PATH_MAX: usize = if cfg!(target_os = "linux") { 108 } else { 104 };

/// Spawns `altd <alt-dir>` detached as a background daemon. `altd` sits next
/// to the running `alt` binary. `None` if it can't be located or spawned.
/// The child is kept to tell whether it still runs.
fn spawn_daemon(alt_dir: &Path) -> Option<std::process::Child> {
    let altd = std::env::current_exe().ok()?.with_file_name("altd");
    Command::new(altd)
        .arg(alt_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}
