//! Which `altd` serves a repository, and what it declares.
//!
//! The daemon says it in lines: its pid, the path of its binary, that
//! file's mtime in nanoseconds and its size, the capabilities the daemon
//! declares, separated by spaces, and where it looks for locales
//! ([`locale_path`](crate::daemon::locale_path)). A daemon from before
//! capabilities were declared says the first four.
//!
//! It writes them to `daemon.meta` next to its socket once it listens,
//! by which a client tells which process to stop where the daemon is not
//! one to give a request to. And it says them on each connection that
//! asks ([`HELLO`]): a client gives its request only to a daemon that
//! said them on the connection the request goes out on, since the file
//! may be that of a daemon which listened there before.

use std::path::Path;

/// Declared by a daemon that records in the synced markers what it syncs.
/// One that does not leaves the markers behind what is on disk, and what
/// lies past them is taken for never written if it is later found damaged:
/// no write is given to such a daemon.
pub const SYNCED_MARKERS: &str = "synced-markers";

/// Declared by a daemon that takes the author and the committer of what
/// it writes from the caller's variables and the configuration, each for
/// itself, and makes nobody up. One that does not would write a committer
/// the caller never named: no request is given to such a daemon.
pub const CALLER_SIGNING: &str = "caller-signing";

/// Declared by a daemon that records the stat of a file it wrote only
/// beside the entry the file was written from, and believes no snapshot
/// of a daemon that recorded more. One that does not may take a changed
/// file for unchanged by its stat: no request is given to such a daemon.
pub const EXACT_STATS: &str = "exact-stats";

/// What this program needs a daemon to declare.
const NEEDED: [&str; 3] = [SYNCED_MARKERS, CALLER_SIGNING, EXACT_STATS];

/// The mtime in nanoseconds and the size of the file at `path`.
fn identity(path: &Path) -> Option<(u128, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?;
    let since = mtime.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((since.as_nanos(), meta.len()))
}

/// What this process says of itself as a daemon: of its binary, what
/// the file was when this was first asked, which is as the daemon
/// starts. The file may be another by the time a client asks.
fn declaration() -> Option<&'static str> {
    static SAID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let said = SAID.get_or_init(|| {
        let altd = std::env::current_exe().ok()?;
        let (mtime, size) = identity(&altd)?;
        let pid = std::process::id();
        Some(format!(
            "{pid}\n{}\n{mtime}\n{size}\n{}\n{}\n",
            altd.display(),
            NEEDED.join(" "),
            crate::daemon::locale_path()
        ))
    });
    said.as_deref()
}

/// What a client sends first on a connection to be told what the daemon
/// is. To a daemon from before it was asked, it is a request of more
/// arguments than the frame holds: such a daemon runs nothing and hangs
/// up.
pub const HELLO: &[u8] = b"\xff\xff\xff\xffdeclare";

/// The frame of the request a client sends on `stream`, the daemon
/// having first said what it is where the client asked.
pub fn asked(stream: &mut (impl std::io::Read + std::io::Write)) -> std::io::Result<Vec<u8>> {
    let frame = crate::daemon::read_frame(stream)?;
    if frame != HELLO {
        return Ok(frame);
    }
    let said = declaration().unwrap_or_default();
    crate::daemon::write_frame(stream, said.as_bytes())?;
    crate::daemon::read_frame(stream)
}

/// What came of asking the daemon on a socket what it is.
#[cfg(unix)]
pub enum Greeted {
    /// a connection to a daemon that said it is [`Daemon::Ours`]
    Ours(std::os::unix::net::UnixStream),
    /// a daemon answers there that said anything else, or hung up
    Other,
    /// one listens there that did not say what it is in the time given
    Mute,
    /// nothing listens there
    Silent,
}

/// A stream read until a moment: a read that would go on past it fails,
/// however many reads came before.
#[cfg(unix)]
struct Until<'s>(&'s std::os::unix::net::UnixStream, std::time::Instant);

#[cfg(unix)]
impl std::io::Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.1.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        (&mut &*self.0).read(buf)
    }
}

/// Connects to the daemon on `sock` and asks it what it is, waiting no
/// longer than `within`, all told, for it to have said.
#[cfg(unix)]
pub fn greet(sock: &Path, within: std::time::Duration) -> Greeted {
    let Ok(mut stream) = std::os::unix::net::UnixStream::connect(sock) else {
        return Greeted::Silent;
    };
    let until = std::time::Instant::now() + within;
    let said = (|| {
        crate::daemon::write_frame(&mut stream, HELLO)?;
        let said = crate::daemon::read_frame(&mut Until(&stream, until))?;
        stream.set_read_timeout(None)?;
        Ok::<_, std::io::Error>(String::from_utf8(said).ok())
    })();
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    match said.map(|said| said.map(|said| told(&said))) {
        Ok(Some(Daemon::Ours)) => Greeted::Ours(stream),
        Err(e) if matches!(e.kind(), TimedOut | WouldBlock) => Greeted::Mute,
        _ => Greeted::Other,
    }
}

/// The process `daemon.meta` under `alt_dir` names.
#[cfg(unix)]
pub fn process(alt_dir: &Path) -> Option<u32> {
    let said = std::fs::read_to_string(alt_dir.join("daemon.meta")).ok()?;
    said.lines().next()?.parse().ok()
}

/// Records the running daemon next to its socket. Best-effort: without
/// the file no client gives this daemon a request.
pub fn write(alt_dir: &Path) -> Option<()> {
    let content = declaration()?;
    let path = alt_dir.join("daemon.meta");
    // renamed into place, so that a client never reads half of it
    let tmp = path.with_extension("meta.tmp");
    std::fs::write(&tmp, content).ok()?;
    std::fs::rename(&tmp, &path).ok()
}

/// What `daemon.meta` says of the daemon of a repository.
#[derive(Debug, PartialEq, Eq)]
pub enum Daemon {
    /// a live process running the `altd` beside this program, declaring
    /// what this program needs of it
    Ours,
    /// that daemon, looking for locales where this program does not: it
    /// would match this program's texts in another locale than the one
    /// named to it
    Elsewhere,
    /// a live process that is not that: another build, or one that
    /// declares less
    Other(u32),
    /// nothing that tells: no file, one that does not parse, or the
    /// process it names is gone
    Unknown,
}

/// Reads `daemon.meta` under `alt_dir`.
#[cfg(unix)]
pub fn read(alt_dir: &Path) -> Daemon {
    match std::fs::read_to_string(alt_dir.join("daemon.meta")) {
        Ok(content) => told(&content),
        Err(_) => Daemon::Unknown,
    }
}

/// What the lines `content` say of the daemon that wrote them.
#[cfg(unix)]
fn told(content: &str) -> Daemon {
    let parsed = (|| {
        let mut lines = content.lines();
        let pid: u32 = lines.next()?.parse().ok()?;
        let path = lines.next()?.to_owned();
        let mtime: u128 = lines.next()?.parse().ok()?;
        let size: u64 = lines.next()?.parse().ok()?;
        let declared = lines.next().unwrap_or("");
        let declares = |needed: &&str| declared.split(' ').any(|word| word == *needed);
        let declared = NEEDED.iter().all(declares);
        let locales = lines.next().unwrap_or("") == crate::daemon::locale_path();
        Some((pid, path, (mtime, size), declared, locales))
    })();
    let Some((pid, path, identity_then, declared, locales)) = parsed else {
        return Daemon::Unknown;
    };
    if alt_os::sys::kill(pid as i32, 0).is_err() {
        return Daemon::Unknown;
    }
    let ours = std::env::current_exe()
        .ok()
        .map(|alt| alt.with_file_name("altd"))
        .filter(|altd| altd.display().to_string() == path)
        .and_then(|altd| identity(&altd));
    match (declared && ours == Some(identity_then), locales) {
        (true, true) => Daemon::Ours,
        (true, false) => Daemon::Elsewhere,
        (false, _) => Daemon::Other(pid),
    }
}

/// Stops the daemon that answers for `alt_dir`, of whichever build:
/// what it holds of the store in memory is about to be out of date in a
/// way it does not look for. `false` when one goes on answering, or
/// answers and left no meta to tell which process it is.
#[cfg(unix)]
pub fn stop(alt_dir: &Path) -> bool {
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};

    let sock = alt_dir.join("daemon.sock");
    if UnixStream::connect(&sock).is_err() {
        return true;
    }
    let meta = std::fs::read_to_string(alt_dir.join("daemon.meta")).unwrap_or_default();
    let Some(pid) = meta
        .lines()
        .next()
        .and_then(|line| line.parse::<i32>().ok())
    else {
        return false;
    };
    let _ = alt_os::sys::kill(pid, alt_os::sys::SIGTERM);
    let deadline = Instant::now() + Duration::from_secs(5);
    while UnixStream::connect(&sock).is_ok() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::daemon::{Request, read_frame, write_frame};
    use std::os::unix::net::UnixStream;

    #[test]
    fn a_daemon_says_what_it_is_where_it_is_asked_and_then_takes_the_request() {
        let request = Request {
            args: vec!["status".into()],
            ..Request::default()
        };
        let (mut client, mut daemon) = UnixStream::pair().unwrap();
        write_frame(&mut client, HELLO).unwrap();
        write_frame(&mut client, &request.encode()).unwrap();
        assert_eq!(asked(&mut daemon).unwrap(), request.encode());
        let said = String::from_utf8(read_frame(&mut client).unwrap()).unwrap();
        let pid = std::process::id().to_string();
        assert_eq!(said.lines().next(), Some(pid.as_str()));
        assert_eq!(said.lines().nth(4), Some(NEEDED.join(" ").as_str()));
        // a client from before daemons were asked sends its request at once
        write_frame(&mut client, &request.encode()).unwrap();
        assert_eq!(asked(&mut daemon).unwrap(), request.encode());
        // and a daemon from before takes the question for no request
        assert!(Request::decode(HELLO).is_err());
    }

    #[test]
    fn an_answer_that_comes_a_byte_at_a_time_is_not_waited_for_past_the_limit() {
        use std::io::Write;
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("s");
        let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let slow = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            assert_eq!(read_frame(&mut client).unwrap(), HELLO);
            // a frame of a thousand bytes, of which one comes now and then
            let _ = client.write_all(&1000u32.to_le_bytes());
            for _ in 0..60 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let _ = client.write_all(b"x");
            }
        });
        let began = std::time::Instant::now();
        let greeted = greet(&sock, std::time::Duration::from_millis(300));
        assert!(matches!(greeted, Greeted::Mute));
        assert!(began.elapsed() < std::time::Duration::from_millis(1500));
        slow.join().unwrap();
    }
}
