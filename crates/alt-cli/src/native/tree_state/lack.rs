//! What the system had no more of where a tree could not be watched.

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

/// Why a tree is not watched whose watching ended, for the reason `why`
/// where one is known.
pub(in crate::native::tree_state) fn ended(why: Option<&str>) -> String {
    let why = why.unwrap_or("its events could no longer be read");
    format!("watching it ended: {why}")
}
