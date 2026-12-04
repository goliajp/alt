//! What `altd` says of itself where no terminal hears it: why it ended, a
//! request it could not serve, a panic and where it happened. A file next
//! to its socket, `daemon.log`; once it holds [`MOST`] bytes it is moved to
//! `daemon.log.old` and begun again, so the two keep the last of it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MOST: u64 = 256 << 10;

/// The log of the daemon of the repository whose control directory is `alt_dir`.
pub fn path(alt_dir: &Path) -> PathBuf {
    alt_dir.join("daemon.log")
}

/// Adds `line` to the log under `alt_dir`, with the time and this process.
/// What cannot be written is lost: the log is where it would be told.
pub fn say(alt_dir: &Path, line: &str) {
    write(alt_dir, &format!("altd {}: {line}", std::process::id()));
}

/// Notes in the log under `alt_dir` that this process, a command, asked
/// the daemon `daemon` to end.
pub fn asked_to_end(alt_dir: &Path, daemon: u32) {
    let me = std::process::id();
    write(alt_dir, &format!("alt {me}: asked altd {daemon} to end"));
}

/// Whether the log under `alt_dir` tells of the end of the daemon
/// `daemon`: why it ended, or that a command asked it to.
pub fn ended(alt_dir: &Path, daemon: u32) -> bool {
    let own = format!(" altd {daemon}: ended: ");
    let asked = format!(": asked altd {daemon} to end\n");
    ["daemon.log.old", "daemon.log"].iter().any(|name| {
        let log = std::fs::read_to_string(alt_dir.join(name)).unwrap_or_default();
        log.contains(&own) || log.contains(&asked)
    })
}

fn write(alt_dir: &Path, said: &str) {
    let path = path(alt_dir);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() >= MOST) {
        let _ = std::fs::rename(&path, alt_dir.join("daemon.log.old"));
    }
    let open = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path);
    let Ok(mut file) = open else { return };
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    // one write, which appends whole beside other writers
    let said = format!("{secs} {said}\n");
    let _ = file.write_all(said.as_bytes());
}

/// Runs `serve` for the repository whose control directory is `alt_dir`,
/// and says in its log why it ended, and every panic of this process with
/// where it happened.
pub fn logged<E: std::fmt::Display>(
    alt_dir: &Path,
    serve: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    panics_into(alt_dir.to_path_buf());
    let ended = serve();
    let why = match &ended {
        Ok(()) => "no request came in the idle time".to_owned(),
        Err(e) => e.to_string(),
    };
    say(alt_dir, &format!("ended: {why}"));
    ended
}

fn panics_into(alt_dir: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        say(&alt_dir, &format!("panicked: {info}"));
    }));
}

#[cfg(test)]
mod tests {
    use super::{MOST, asked_to_end, ended, logged, path, say};

    #[test]
    fn a_daemon_is_known_to_have_ended_by_its_own_word_or_by_a_command_that_asked_it_to() {
        let dir = alt_os::temp::tempdir().unwrap();
        let me = std::process::id();
        assert!(!ended(dir.path(), me));
        say(dir.path(), "request error: none");
        assert!(!ended(dir.path(), me));
        say(dir.path(), "ended: no request came in the idle time");
        assert!(ended(dir.path(), me));
        asked_to_end(dir.path(), 12);
        assert!(ended(dir.path(), 12));
        assert!(!ended(dir.path(), 1));
        assert!(!ended(dir.path(), 112));
    }

    #[test]
    fn why_the_daemon_ended_and_where_it_panicked_are_in_its_log() {
        let dir = alt_os::temp::tempdir().unwrap();
        let ended = logged(dir.path(), || Err::<(), _>("the socket is gone"));
        assert!(ended.is_err());
        let panicked = std::panic::catch_unwind(|| {
            logged(dir.path(), || -> Result<(), String> {
                panic!("held wrong")
            })
        });
        // the hook is the process's: the next panic is told on stderr again
        let _ = std::panic::take_hook();
        assert!(panicked.is_err());
        let log = std::fs::read_to_string(path(dir.path())).unwrap();
        let mine = format!("altd {}: ", std::process::id());
        assert!(
            log.contains(&format!("{mine}ended: the socket is gone")),
            "{log}"
        );
        assert!(
            log.contains(&format!("{mine}panicked: panicked at ")),
            "{log}"
        );
        assert!(
            log.contains("daemon_log.rs:") && log.contains("held wrong"),
            "{log}"
        );
    }

    #[test]
    fn a_full_log_is_moved_aside_and_begun_again() {
        let dir = alt_os::temp::tempdir().unwrap();
        let full = vec![b'x'; MOST as usize];
        std::fs::write(path(dir.path()), &full).unwrap();
        say(dir.path(), "after it");
        let old = std::fs::read(dir.path().join("daemon.log.old")).unwrap();
        assert_eq!(old, full);
        let log = std::fs::read_to_string(path(dir.path())).unwrap();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.ends_with(": after it\n"), "{log}");
    }
}
