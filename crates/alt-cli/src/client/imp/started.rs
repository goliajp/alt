//! The daemon this process starts, and whether it comes to answer.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::daemon_meta::{self, Daemon};

/// Whether a daemon this process started was gone at once with none
/// answering in its place.
pub(super) fn cannot_start() -> bool {
    CANNOT_START.load(Ordering::Relaxed)
}

/// Starts the daemon of `alt_dir` and waits for it to answer on `sock`
/// as this program's own: it listens before it writes its meta, and the
/// request waits for both, five seconds at most. A daemon that answers
/// in its place and is another's is not waited for, nor is one that
/// listened in its place and is gone.
pub(super) fn started(alt_dir: &Path, sock: &Path) -> Option<UnixStream> {
    // what the meta says now was written before the daemon started here
    let before = daemon_meta::text(alt_dir);
    let mut child = spawn_daemon(alt_dir)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let (mut stream, mut gone) = (None, false);
    loop {
        // looked at first: a daemon that is gone answers no more, and
        // what answers from then on is one another client started
        if !gone && !matches!(child.try_wait(), Ok(None)) {
            (stream, gone) = (None, true);
        }
        // nor does the one in its place stay for certain
        stream = stream.filter(|stream| !gone || listens(stream));
        stream = stream.or_else(|| UnixStream::connect(sock).ok());
        match stream.as_ref().map(|_| daemon_meta::read(alt_dir)) {
            Some(Daemon::Ours) => return stream,
            // the daemon that listens in the place of the one that is
            // gone says it is not this program's: it never will be. A
            // meta that is as it was is not that daemon's, which has yet
            // to write its own
            Some(Daemon::Other(_) | Daemon::Elsewhere)
                if gone && daemon_meta::text(alt_dir) != before =>
            {
                return None;
            }
            _ => {}
        }
        // one that could not start, with none in its place, is not
        // waited for
        if gone && stream.is_none() {
            CANNOT_START.store(true, Ordering::Relaxed);
            return None;
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Whether the daemon `stream` is connected to is still there: it says
/// nothing before it is asked, and a read finds the end where it is gone.
fn listens(stream: &UnixStream) -> bool {
    use std::io::Read;
    let waits = |read: std::io::Result<usize>| matches!(read, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock);
    let mut stream = stream;
    stream.set_nonblocking(true).is_ok()
        && waits(stream.read(&mut [0]))
        && stream.set_nonblocking(false).is_ok()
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
