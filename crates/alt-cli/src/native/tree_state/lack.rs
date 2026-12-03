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
