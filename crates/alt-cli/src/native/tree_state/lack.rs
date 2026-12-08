//! Why a tree is not watched, and what decides whether to try again.

use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// What decides whether a tree can be watched, as far as it can change
/// while the process runs.
#[derive(PartialEq, Eq)]
pub(in crate::native::tree_state) struct Basis {
    /// the device and inode of the root
    pub(super) root: Option<(u64, u64)>,
    /// what is mounted where
    pub(super) mounts: Vec<u8>,
}

impl Basis {
    pub(super) fn of(root: &Path) -> Basis {
        let root = std::fs::metadata(root).ok().map(|m| (m.dev(), m.ino()));
        let mounts = std::fs::read("/proc/self/mountinfo").unwrap_or_default();
        Basis { root, mounts }
    }
}

/// What the system had no more of for a user whose tree could not be
/// watched.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::native::tree_state) enum Lack {
    /// inotify instances, which other processes of the user give back
    /// as they end: a tree short of one is tried again at every scan,
    /// which fails at once while there is none
    Instances,
    /// watches, of which the tree needs more than there are, or than
    /// it may take: not tried again
    Watches,
}

impl Lack {
    /// Why the tree is not watched, as a command says it.
    pub(super) fn said(&self) -> &'static str {
        match self {
            Lack::Instances => {
                "the system gives this user no more inotify instances \
                 (fs.inotify.max_user_instances), or this process no more descriptors"
            }
            Lack::Watches => {
                "the tree has more directories than there are inotify watches for it \
                 (fs.inotify.max_user_watches)"
            }
        }
    }
}

/// Why a tree that a panic may have left half changed is not watched.
pub(in crate::native::tree_state) const PANICKED: &str =
    "a command that looked at it ended in a panic";

/// Why a tree is not watched where case is ignored: by the setting, or
/// on a file system that takes names differing in case for one, which
/// ignores it whatever the setting says.
pub(in crate::native::tree_state) const CASE_IGNORED: &str = "case is ignored in this tree \
     (core.ignoreCase, or a file system that takes names differing in case for one), \
     and an event names a file as it is spelled on disk, which need not be how \
     the index spells it";

/// Why a tree is not watched whose watching ended, for the reason `why`
/// where one is known.
pub(in crate::native::tree_state) fn ended(why: Option<&str>) -> String {
    let why = why.unwrap_or("its events could no longer be read");
    format!("watching it ended: {why}")
}
