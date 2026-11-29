//! The patch of a diff, with the paths in conflict as git shows them: the
//! file of a path both sides have against the two, and that of any other
//! against our side where we have it.

use super::listed::{Conflict, Listed};
use super::worktree::Worktree;
use super::*;
use crate::combined::{self, Held};
use crate::tree_changes::TreeFile;

impl NativeRepo<'_> {
    /// Writes the patch of what a diff `listed`. The files in `conflicts`
    /// that both sides have come first, whatever was filtered.
    pub(super) fn patches(
        &self,
        buf: &mut Vec<u8>,
        listed: &[Listed<'_>],
        conflicts: &[Conflict],
        disk: Option<&Worktree>,
        semantic: bool,
        style: &Style<'_>,
    ) -> Res<()> {
        for conflict in conflicts.iter().filter(|conflict| conflict.of_both()) {
            self.against_both(buf, conflict, disk, style)?;
        }
        for entry in listed {
            match entry {
                Listed::Unmerged(conflict) | Listed::Ours(_, conflict) if conflict.of_both() => {}
                Listed::Unmerged(conflict) => {
                    buf.extend_from_slice(b"* Unmerged path ");
                    buf.extend_from_slice(&style.name("", &conflict.path));
                    buf.push(b'\n');
                }
                Listed::Ours(pair, _) | Listed::Changed(pair) => {
                    self.patch_of(buf, pair, disk, semantic, style)?;
                }
            }
        }
        Ok(())
    }

    /// The file of a path both sides have, against the two.
    fn against_both(
        &self,
        buf: &mut Vec<u8>,
        conflict: &Conflict,
        disk: Option<&Worktree>,
        style: &Style<'_>,
    ) -> Res<()> {
        let side = |entry: &Option<WorkEntry>| {
            entry.as_ref().map(|entry| TreeFile {
                oid: entry.oid,
                mode: entry.mode,
            })
        };
        let held = match &conflict.file {
            Some(file) => Some(Held {
                mode: file.mode,
                bytes: self.side_bytes(Some(file), disk)?,
            }),
            None => None,
        };
        let mut parent = |side: Option<TreeFile>| match side {
            Some(side) => self.blob_bytes(side.oid),
            None => Ok(Vec::new()),
        };
        let sides = [side(&conflict.ours), side(&conflict.theirs)];
        combined::write_held(
            buf,
            &conflict.path,
            &sides,
            &mut parent,
            (held.as_ref(), !conflict.directory),
            style,
        )
    }
}
