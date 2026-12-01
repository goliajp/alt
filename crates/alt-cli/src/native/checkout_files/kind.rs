//! What decides how a directory takes names: the volume it is on, and,
//! on a volume whose directories fold case each for itself, the
//! directory. Two directories of one kind take names alike, and a
//! directory made in one is of its kind.

use std::collections::HashSet;
use std::path::Path;

/// The kind of a directory: its volume, and whether it is marked to
/// fold case where a volume marks its directories one by one.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::native) struct Kind {
    volume: u64,
    marked: bool,
}

impl Kind {
    /// The kind of the directory at `dir`, which is on `volume`.
    /// `markless` are the volumes found to mark none of their
    /// directories: no directory of such a one is asked for its mark. A
    /// directory that does not tell of its mark is taken to have none,
    /// and is of the kind of the others on its volume that have none.
    pub(super) fn of(dir: &Path, volume: u64, markless: &mut HashSet<u64>) -> Kind {
        let marked = !markless.contains(&volume)
            && alt_worktree::control::marked::mark_of(dir).unwrap_or_else(|| {
                markless.insert(volume);
                false
            });
        Kind { volume, marked }
    }
}
