//! A tree that comes where nothing is yet: into the directory of a new
//! workspace, refused where two of its paths meet, and into that of an
//! import, which checks out what a clone by git leaves of it.

use std::collections::HashSet;

use super::apart::Coming;
use super::asking::Asking;
use super::*;

/// The paths an import leaves out of the tree, and each group of paths
/// that met, those that stay first.
pub(in crate::native) type LeftOut = (HashSet<Vec<u8>>, Vec<Vec<BString>>);

impl NativeRepo<'_> {
    /// The checks of a tree that comes into a directory which has no
    /// `.alt` yet to tell by whether names fold there: those of a
    /// checkout, and that no two of its paths meet where the directory
    /// itself, asked, takes their names for one.
    pub(in crate::native) fn ensure_tree_can_come(&self, target: &[WorkEntry]) -> Res<()> {
        self.preflight_checkout(&[], target)?;
        if Asking::new(self).takes(b"")?.folds {
            self.new_apart_fresh(&Coming::of(&[], target, &HashSet::new()), true)?;
        }
        Ok(())
    }

    /// What a clone by git leaves out of the tree of `entries` on a file
    /// system where a file and a directory in it have one name: of such
    /// names the path written last stays, with the paths beneath it. The
    /// paths left out, and each group of paths that met, those that stay
    /// first.
    pub(in crate::native) fn left_out(&self, entries: &[WorkEntry]) -> Res<LeftOut> {
        let mut out: HashSet<Vec<u8>> = HashSet::new();
        let mut groups = Vec::new();
        let folds = Asking::new(self).takes(b"")?.folds;
        if !self.may_meet(entries.iter().map(|e| &e.path))? {
            return Ok((out, groups));
        }
        loop {
            let live = entries.iter().map(|e| &e.path);
            let live: Vec<&BString> = live.filter(|p| !out.contains(p.as_slice())).collect();
            let clashes = self.clashes(&live, folds)?;
            let mut clashes = clashes.iter().filter(|c| !c.beneath.is_empty()).peekable();
            if clashes.peek().is_none() {
                return Ok((out, groups));
            }
            for clash in clashes {
                let last = *clash.files.iter().max().expect("a clash has a file");
                let after = clash.beneath.iter().filter(|index| **index > last);
                let mut stay: Vec<usize> = after.copied().collect();
                if stay.is_empty() {
                    stay.push(last);
                }
                let all = clash.files.iter().chain(&clash.beneath);
                let gone: Vec<usize> = all.copied().filter(|i| !stay.contains(i)).collect();
                out.extend(gone.iter().map(|index| live[*index].to_vec()));
                let group = stay.iter().chain(&gone).map(|index| live[*index].clone());
                groups.push(group.collect());
            }
        }
    }
}
