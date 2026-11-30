//! What going on from where a search is would read to hold it to what an
//! answer could have said, kept as the search goes.
use super::WORK;
use super::trees::KEPT;
use alt_git_codec::ObjectId;
use alt_pack_segment::Oid;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// the trees of a commit from its own down to the directory, each with its bytes
pub(super) type Path = Rc<[(ObjectId, u64)]>;
/// A tree is kept in less than this many times its bytes, sorted too: an
/// entry is written in its name and twenty-seven bytes at the least, and kept
/// as its name and sixty-eight.
const KEPT_IN: u64 = 3;

/// The commits the next request may name, each with the trees that holding
/// an entry to it reads: those the search is at, and those it found to have
/// changed an entry, where the entries that are not told are sought again.
/// Holding to them reads each tree once where all are kept at once, and each
/// tree once for each commit at the most.
#[derive(Default)]
pub(super) struct Owed {
    paths: HashMap<Oid, Path>,
    counted: HashSet<Oid>,
    /// the bytes of the trees of the commits counted, a tree of two counted twice
    each: u64,
    /// those trees with how many of the commits have each, and their bytes once
    trees: HashMap<ObjectId, (u32, u64)>,
    once: u64,
}
impl Owed {
    pub(super) fn weigh(&mut self, commit: Oid, path: Path) {
        if !self.counted.contains(&commit) {
            self.paths.insert(commit, path);
        }
    }
    pub(super) fn path(&self, commit: &Oid) -> Path {
        self.paths.get(commit).cloned().unwrap_or_else(|| [].into())
    }
    /// counts a commit the next request may name
    pub(super) fn count(&mut self, commit: Oid) {
        if !self.counted.insert(commit) {
            return;
        }
        for (tree, bytes) in self.path(&commit).iter() {
            self.each += bytes;
            let (commits, _) = self.trees.entry(*tree).or_insert((0, *bytes));
            *commits += 1;
            if *commits == 1 {
                self.once += bytes;
            }
        }
    }
    /// the search is at `commit` no longer and found nothing there
    pub(super) fn leave(&mut self, commit: &Oid) {
        if !self.counted.remove(commit) {
            return;
        }
        for (tree, bytes) in self.path(commit).iter() {
            self.each -= bytes;
            if let Some((commits, _)) = self.trees.get_mut(tree) {
                *commits -= 1;
                if *commits == 0 {
                    self.trees.remove(tree);
                    self.once -= bytes;
                }
            }
        }
    }
    /// whether a request that names the commits counted holds them to what
    /// they have within what it may read for that
    fn held_within(&self) -> bool {
        let kept_at_once = self.trees.len() <= KEPT.0 && self.once * KEPT_IN <= KEPT.1 as u64;
        kept_at_once || self.each <= WORK
    }
    /// Has the search leave `left`, where it found nothing there, and be at
    /// each of `reached`, where the next request can still be held to all
    /// that are counted then: whether it is so.
    pub(super) fn moved(&mut self, left: Option<&Oid>, reached: &[Oid]) -> bool {
        let left = left.filter(|commit| self.counted.contains(*commit));
        let new: Vec<Oid> = (reached.iter().copied())
            .filter(|commit| !self.counted.contains(commit))
            .collect();
        left.into_iter().for_each(|commit| self.leave(commit));
        new.iter().for_each(|commit| self.count(*commit));
        let held = self.held_within();
        if !held {
            new.iter().for_each(|commit| self.leave(commit));
            left.into_iter().for_each(|commit| self.count(*commit));
        }
        held
    }
}
