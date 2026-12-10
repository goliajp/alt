//! A daemon a command sent SIGTERM and did not see end: a stopped one,
//! one that cannot take the signal yet, and one whose socket another
//! process still holds. It ends later, and leaves its socket and its meta
//! behind; the next command that finds them does not take it for one
//! that ended unasked.

use std::path::{Path, PathBuf};

fn path(alt_dir: &Path) -> PathBuf {
    alt_dir.join("daemon.asked")
}

/// Notes beside the meta under `alt_dir` that the daemon `named` was sent
/// SIGTERM. What cannot be written is lost: the next command then warns
/// of an end it need not.
pub(super) fn note(alt_dir: &Path, named: u32) {
    let _ = std::fs::write(path(alt_dir), format!("{named}\n"));
}

/// Whether a command sent SIGTERM to the daemon `named` of `alt_dir`.
pub fn was_asked(alt_dir: &Path, named: u32) -> bool {
    let said = std::fs::read_to_string(path(alt_dir)).unwrap_or_default();
    said.trim_end().parse() == Ok(named)
}

/// Takes the note away: a daemon that comes to listen has not been
/// asked anything, whatever process the note names.
pub(super) fn clear(alt_dir: &Path) {
    let _ = std::fs::remove_file(path(alt_dir));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_daemon_noted_was_asked() {
        let dir = alt_os::temp::tempdir().unwrap();
        assert!(!was_asked(dir.path(), 7));
        note(dir.path(), 7);
        assert!(was_asked(dir.path(), 7));
        assert!(!was_asked(dir.path(), 8));
        clear(dir.path());
        assert!(!was_asked(dir.path(), 7));
    }
}
