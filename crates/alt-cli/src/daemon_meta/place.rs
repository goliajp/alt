//! Which repository a daemon serves: the control directory it opened, by
//! the path it opened it at and by the device and inode the system gives
//! it. A repository moved while its daemon runs takes the daemon's socket
//! along, and the daemon would serve the path it no longer is at.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The device and inode of what is at `path`.
fn identity(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

/// The control directory this daemon serves, with its device and inode.
static SERVED: OnceLock<(PathBuf, (u64, u64))> = OnceLock::new();

/// Takes `alt_dir`, as it is now, for the control directory this daemon
/// serves. `None` where it cannot be read, or was taken before.
pub fn serving(alt_dir: &Path) -> Option<()> {
    let id = identity(alt_dir)?;
    SERVED.set((alt_dir.to_owned(), id)).ok()
}

/// What this daemon says of what it serves: device, inode and path, or
/// nothing where it serves nothing yet.
pub(super) fn declared() -> String {
    match SERVED.get() {
        Some((path, (dev, ino))) => format!("{dev} {ino} {}", path.display()),
        None => String::new(),
    }
}

/// Whether the daemon that said `line` of what it serves serves the
/// control directory `alt_dir`: what it opened is still at the path it
/// opened it at, and is `alt_dir`.
pub(super) fn serves(line: &str, alt_dir: &Path) -> bool {
    let mut words = line.splitn(3, ' ');
    let (Some(dev), Some(ino), Some(path)) = (words.next(), words.next(), words.next()) else {
        return false;
    };
    let (Ok(dev), Ok(ino)) = (dev.parse(), ino.parse()) else {
        return false;
    };
    let opened = Some((dev, ino));
    identity(Path::new(path)) == opened && identity(alt_dir) == opened
}

/// Whether the daemon `daemon.meta` under `alt_dir` names said it served a
/// control directory this one is not: one that ended of itself once the
/// repository it served was moved here.
pub(crate) fn left_behind(alt_dir: &Path) -> bool {
    let Ok(said) = std::fs::read_to_string(alt_dir.join("daemon.meta")) else {
        return false;
    };
    said.lines()
        .nth(6)
        .is_some_and(|line| !line.is_empty() && !serves(line, alt_dir))
}

/// Whether the control directory this daemon serves is no longer at the
/// path it was opened at: the repository was moved, or another one put in
/// its place.
pub fn moved() -> bool {
    SERVED
        .get()
        .is_some_and(|(path, id)| identity(path) != Some(*id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a daemon serving `dir` says of it.
    fn line_of(dir: &Path) -> String {
        let (dev, ino) = identity(dir).unwrap();
        format!("{dev} {ino} {}", dir.display())
    }

    #[test]
    fn a_daemon_serves_the_directory_it_opened_while_it_is_where_it_was_opened() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let (one, two) = (tmp.path().join("one"), tmp.path().join("two"));
        std::fs::create_dir(&one).unwrap();
        let said = line_of(&one);
        assert!(serves(&said, &one));
        assert!(!serves("", &one));
        assert!(!serves("1 2", &one));

        // moved away: neither the old place nor the new one is served
        std::fs::rename(&one, &two).unwrap();
        assert!(!serves(&said, &two));
        assert!(!serves(&said, &one));

        // another directory put where it was is not the one opened
        std::fs::create_dir(&one).unwrap();
        assert!(!serves(&said, &one));
        assert!(serves(&line_of(&one), &one));
    }
}
