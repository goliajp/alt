//! What `altd` says of itself where no terminal hears it: why it ended, a
//! request it could not serve, a panic and where it happened. A file next
//! to its socket, `daemon.log`; once it holds [`MOST`] bytes it is moved to
//! `daemon.log.old` and begun again, so the two keep the last of it.

use std::fs::File;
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

fn write(alt_dir: &Path, said: &str) {
    let Some(mut file) = opened(alt_dir) else {
        return;
    };
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    // one write, which appends whole beside other writers
    let said = format!("{secs} {said}\n");
    let _ = file.write_all(said.as_bytes());
}

/// The log under `alt_dir`, opened to append to, moved aside first where
/// it is full. Writers that find it full at once move it aside one after
/// the other, each holding a lock on it, and only while it is still the
/// log and still full: none moves the log another has just begun over
/// what the first moved aside.
fn opened(alt_dir: &Path) -> Option<File> {
    let path = path(alt_dir);
    loop {
        let open = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path);
        let file = open.ok()?;
        if file.metadata().ok()?.len() < MOST {
            return Some(file);
        }
        alt_os::lock::acquire(&file, alt_os::lock::Mode::Exclusive).ok()?;
        if is_at(&file, &path) && file.metadata().ok()?.len() >= MOST {
            std::fs::rename(&path, alt_dir.join("daemon.log.old")).ok()?;
        }
        // the lock goes with the file, which is opened again
    }
}

/// Whether `file` is the one at `path`.
#[cfg(unix)]
fn is_at(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let (Ok(open), Ok(there)) = (file.metadata(), std::fs::metadata(path)) else {
        return false;
    };
    (open.dev(), open.ino()) == (there.dev(), there.ino())
}

/// Whether `file` is the one at `path`: the daemon runs only where the
/// system tells files apart, and elsewhere none writes beside another.
#[cfg(not(unix))]
fn is_at(_: &File, _: &Path) -> bool {
    true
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
    use super::{MOST, logged, path, say};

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

    /// Writers that find the log full at once move it aside once: what
    /// was moved aside is the full log, and each line is in the new one.
    #[test]
    fn a_full_log_is_moved_aside_once_by_writers_that_find_it_full_at_once() {
        let full = vec![b'x'; MOST as usize];
        for round in 0..40 {
            let dir = alt_os::temp::tempdir().unwrap();
            std::fs::write(path(dir.path()), &full).unwrap();
            let all = std::sync::Arc::new(std::sync::Barrier::new(16));
            let writers: Vec<_> = (0..16)
                .map(|n| {
                    let (dir, all) = (dir.path().to_owned(), all.clone());
                    std::thread::spawn(move || {
                        all.wait();
                        say(&dir, &format!("writer {n}"));
                    })
                })
                .collect();
            for writer in writers {
                writer.join().unwrap();
            }
            let old = std::fs::read(dir.path().join("daemon.log.old")).unwrap();
            assert!(
                old == full,
                "round {round}: {} bytes moved aside",
                old.len()
            );
            let log = std::fs::read_to_string(path(dir.path())).unwrap();
            for n in 0..16 {
                let line = format!(": writer {n}\n");
                assert!(log.contains(&line), "round {round}: {log}");
            }
        }
    }
}
