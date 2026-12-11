//! What a three-way merge makes of one path.

use super::*;

/// One path's merge resolution.
pub(in crate::native) struct Resolved {
    pub(in crate::native) path: BString,
    /// The clean result entry (`None` = deleted); meaningless when conflicted.
    pub(in crate::native) entry: Option<WorkEntry>,
    pub(in crate::native) conflicted: bool,
    /// Bytes to write to the working tree on conflict (markers or the kept
    /// side); `None` for a clean resolution.
    pub(in crate::native) worktree: Option<Vec<u8>>,
    /// The mode of the file those bytes are written as.
    pub(in crate::native) mode: u32,
    /// Unmerged index entries `(stage, entry)` for a conflict.
    pub(in crate::native) stages: Vec<(u8, WorkEntry)>,
    /// What git says of how the path was merged, before any conflict.
    pub(in crate::native) said: Vec<u8>,
}

impl Resolved {
    pub(in crate::native) fn clean(path: BString, entry: Option<WorkEntry>) -> Self {
        Resolved {
            path,
            entry,
            conflicted: false,
            worktree: None,
            mode: 0,
            stages: Vec::new(),
            said: Vec::new(),
        }
    }
}

/// The mode of a file both sides have: the one they agree on, or the one a
/// single side changed from the base. `None` when each side has its own.
pub(super) fn merged_mode(base: Option<u32>, ours: u32, theirs: u32) -> Option<u32> {
    let regular = |mode: u32| mode & 0o170000 == 0o100000;
    match base {
        _ if ours == theirs => Some(ours),
        Some(base) if regular(base) && regular(ours) && regular(theirs) => {
            if ours == base {
                Some(theirs)
            } else if theirs == base {
                Some(ours)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Builds a conflicted resolution: working-tree `bytes` written with `mode`,
/// plus stage 1/2/3 index entries for whichever of base/ours/theirs are
/// present.
pub(super) fn make_conflict(
    path: BString,
    bo: Option<WorkEntry>,
    ao: Option<WorkEntry>,
    to: Option<WorkEntry>,
    bytes: Vec<u8>,
    mode: u32,
) -> Resolved {
    let mut stages = Vec::new();
    if let Some(b) = bo {
        stages.push((1u8, b));
    }
    if let Some(a) = ao {
        stages.push((2u8, a));
    }
    if let Some(t) = to {
        stages.push((3u8, t));
    }
    Resolved {
        path,
        entry: None,
        conflicted: true,
        worktree: Some(bytes),
        mode,
        stages,
        said: Vec::new(),
    }
}
