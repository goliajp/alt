//! The daemon this process starts, and whether it comes to answer.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::daemon_meta::{self, Greeted};

/// Whether a daemon this process started was gone at once with none
/// answering in its place.
pub(super) fn cannot_start() -> bool {
    CANNOT_START.load(Ordering::Relaxed)
}

/// Starts the daemon of `alt_dir` and waits for it to say on `sock` that
/// it is this program's own: no longer than a daemon is given to start.
/// One that answers in its place and says anything else, or hangs up,
/// is not waited for; nor is the place, once the daemon started here is
/// gone and nothing listens.
pub(super) fn started(alt_dir: &Path, sock: &Path) -> Option<UnixStream> {
    let mut child = spawn_daemon(alt_dir)?;
    let deadline = Instant::now() + super::STARTS_WITHIN;
    let mut gone = false;
    loop {
        // looked at before the socket: with the daemon gone and nothing
        // listening, none will
        gone = gone || !matches!(child.try_wait(), Ok(None));
        let left = deadline.saturating_duration_since(Instant::now());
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

/// The process to stop where this program's own daemon, as `daemon.meta`
/// has it, listens and did not say what it is in the time given: the one
/// the meta names, where it is the process that listens on `held`. It is
/// said either way, and where another process listens there none is
/// stopped: every command then waits for it and runs without a daemon.
pub(super) fn mute(alt_dir: &Path, held: &UnixStream) -> Option<u32> {
    let named = daemon_meta::process(alt_dir);
    let listens = alt_os::socket::peer_process(held).ok();
    let (stopped, then) = match named.filter(|named| Some(*named) == listens) {
        Some(named) => (
            Some(named),
            format!("process {named} is stopped and another started"),
        ),
        None => (
            None,
            "another process listens in its place and is left alone".to_owned(),
        ),
    };
    let said = format!(
        "warning: the daemon of this repository did not say what it is within {} seconds: \
         {then}\n",
        super::STARTS_WITHIN.as_secs()
    );
    let _ = crate::diagnostics::emit(said.as_bytes());
    stopped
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
