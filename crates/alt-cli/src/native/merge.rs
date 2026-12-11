//! The three-way merge engine: merge bases, and resolving two trees against
//! a base path by path.

use super::*;

mod landed;
mod local;
mod named;
mod paths_said;
mod reset;
mod resolved;
mod run;
pub use landed::{Stat, Told};
pub(super) use named::Brought;
mod state;
mod upstream;
pub(in crate::native) use paths_said::{Said, say};
pub(in crate::native) use resolved::Resolved;
use resolved::{make_conflict, merged_mode};
pub use run::FastForward;
pub(super) use run::{MergeOutcome, Plan};
mod write;

impl NativeRepo<'_> {
    /// The best common ancestors of two commit sets: common ancestors that no
    /// other common ancestor descends from, in oid order so every run agrees.
    /// Several of them mean a criss-cross history; none, unrelated ones.
    /// Only what the two sets do not share is read.
    pub(super) fn merge_bases(&self, a: &[ObjectId], b: &[ObjectId]) -> Res<Vec<ObjectId>> {
        let mut read = |commit: &ObjectId| -> Res<(Vec<ObjectId>, i64)> {
            let stored = self.store.odb.get(commit)?;
            let stored = stored.ok_or("commit missing from store")?;
            let parsed = alt_git_codec::Commit::parse(&stored.data)?;
            let date = parsed.committer_date().unwrap_or(0);
            Ok((parsed.parents().collect(), date))
        };
        let mut bases = crate::merge_base::paint::merge_bases(&mut read, a, b)?;
        bases.sort();
        Ok(bases)
    }

    /// Every commit reachable from `starts` (inclusive), each with its parents.
    pub(super) fn ancestry(
        &self,
        starts: &[ObjectId],
    ) -> Res<std::collections::HashMap<ObjectId, Vec<ObjectId>>> {
        let mut seen = std::collections::HashMap::new();
        let mut stack = starts.to_vec();
        while let Some(c) = stack.pop() {
            if seen.contains_key(&c) {
                continue;
            }
            let obj = self.store.odb.get(&c)?.ok_or("commit missing from store")?;
            let parents: Vec<ObjectId> =
                alt_git_codec::Commit::parse(&obj.data)?.parents().collect();
            stack.extend(parents.iter().filter(|p| !seen.contains_key(*p)));
            seen.insert(c, parents);
        }
        Ok(seen)
    }

    /// The tree a merge is resolved against. One merge base is used as is. For
    /// a criss-cross, the bases are merged into each other in turn (each pair
    /// against its own merge bases, recursively) into a virtual base, as git
    /// does: picking one base instead lets the merge silently take whichever
    /// side that base happens to agree with. Conflicts inside the virtual base
    /// stay in it as content, so the real merge still sees both versions.
    /// Unrelated histories merge against an empty tree.
    pub(super) fn base_entries(&mut self, bases: &[ObjectId]) -> Res<Vec<WorkEntry>> {
        let Some((&first, rest)) = bases.split_first() else {
            return Ok(Vec::new());
        };
        let mut merged = vec![first];
        let mut acc = self.commit_entries(first)?;
        for &next in rest {
            let inner_bases = self.merge_bases(&merged, &[next])?;
            let inner_base = self.base_entries(&inner_bases)?;
            let theirs = self.commit_entries(next)?;
            let resolved =
                self.merge_trees(&inner_base, &acc, &theirs, "Temporary merge branch 2")?;
            acc = self.virtual_tree(resolved)?;
            merged.push(next);
        }
        Ok(acc)
    }

    /// Flattens a merge result into a tree, keeping each conflicted path's
    /// working-tree bytes (marker-laden text, or the side that still has the
    /// file) as its content.
    fn virtual_tree(&mut self, resolved: Vec<Resolved>) -> Res<Vec<WorkEntry>> {
        let mut out = Vec::with_capacity(resolved.len());
        for r in resolved {
            if !r.conflicted {
                out.extend(r.entry);
                continue;
            }
            let bytes = r.worktree.ok_or("conflict without content")?;
            let oid = self.store.put_blob(&bytes)?;
            out.push(WorkEntry {
                path: r.path,
                oid,
                mode: r.mode,
            });
        }
        Ok(out)
    }

    /// Three-way merges two trees over their common base, path by path.
    pub(super) fn merge_trees(
        &mut self,
        base: &[WorkEntry],
        ours: &[WorkEntry],
        theirs: &[WorkEntry],
        their_label: &str,
    ) -> Res<Vec<Resolved>> {
        self.merge_trees_named(base, ours, theirs, ("HEAD", their_label))
    }

    /// [`merge_trees`](Self::merge_trees) with what a conflict calls each
    /// side: ours, then theirs.
    pub(super) fn merge_trees_named(
        &mut self,
        base: &[WorkEntry],
        ours: &[WorkEntry],
        theirs: &[WorkEntry],
        labels: (&str, &str),
    ) -> Res<Vec<Resolved>> {
        use std::collections::{BTreeSet, HashMap};
        let map = |es: &[WorkEntry]| -> HashMap<BString, WorkEntry> {
            es.iter().map(|e| (e.path.clone(), e.clone())).collect()
        };
        let (bm, om, tm) = (map(base), map(ours), map(theirs));
        let paths: BTreeSet<BString> = bm
            .keys()
            .chain(om.keys())
            .chain(tm.keys())
            .cloned()
            .collect();

        let mut out = Vec::with_capacity(paths.len());
        for path in paths {
            let bo = bm.get(&path).cloned();
            let ao = om.get(&path).cloned();
            let to = tm.get(&path).cloned();
            out.push(self.resolve_path(path, bo, ao, to, labels)?);
        }
        Ok(out)
    }

    /// Resolves one path's three-way state into a clean entry or a conflict.
    fn resolve_path(
        &mut self,
        path: BString,
        bo: Option<WorkEntry>,
        ao: Option<WorkEntry>,
        to: Option<WorkEntry>,
        labels: (&str, &str),
    ) -> Res<Resolved> {
        let same = |x: &Option<WorkEntry>, y: &Option<WorkEntry>| match (x, y) {
            (None, None) => true,
            (Some(p), Some(q)) => p.oid == q.oid && p.mode == q.mode,
            _ => false,
        };
        if same(&ao, &to) {
            return Ok(Resolved::clean(path, ao)); // both agree (incl. both-deleted)
        }
        if same(&ao, &bo) {
            return Ok(Resolved::clean(path, to)); // ours unchanged → take theirs
        }
        if same(&to, &bo) {
            return Ok(Resolved::clean(path, ao)); // theirs unchanged → take ours
        }

        // both sides diverged from base
        match (&ao, &to) {
            (Some(a), Some(t)) => {
                let base_bytes = match &bo {
                    Some(b) => self.blob_bytes(b.oid)?,
                    None => Vec::new(),
                };
                let ours_bytes = self.blob_bytes(a.oid)?;
                let theirs_bytes = self.blob_bytes(t.oid)?;
                let mode = merged_mode(bo.as_ref().map(|b| b.mode), a.mode, t.mode);
                let binary = alt_diff::is_binary(&base_bytes)
                    || alt_diff::is_binary(&ours_bytes)
                    || alt_diff::is_binary(&theirs_bytes);
                let said = paths_said::merging(&path, (bo.as_ref(), a, t), binary, labels);
                let (Some(mode), false) = (mode, binary) else {
                    // keep ours in the working tree, record all three stages
                    let mode = mode.unwrap_or(a.mode);
                    let conflict = make_conflict(path, bo, ao, to, ours_bytes, mode);
                    return Ok(Resolved { said, ..conflict });
                };
                let labels = alt_merge::Labels {
                    ours: labels.0,
                    theirs: labels.1,
                };
                let m = alt_merge::merge(&base_bytes, &ours_bytes, &theirs_bytes, &labels);
                let resolved = if m.is_clean() {
                    let oid = self.store.put_blob(&m.content)?;
                    Resolved::clean(path.clone(), Some(WorkEntry { path, oid, mode }))
                } else {
                    make_conflict(path, bo, ao, to, m.content, mode)
                };
                Ok(Resolved { said, ..resolved })
            }
            // modify/delete: one side changed the file, the other removed it
            (Some(a), None) => {
                let (bytes, mode) = (self.blob_bytes(a.oid)?, a.mode);
                Ok(make_conflict(path, bo, ao, to, bytes, mode))
            }
            (None, Some(t)) => {
                let (bytes, mode) = (self.blob_bytes(t.oid)?, t.mode);
                Ok(make_conflict(path, bo, ao, to, bytes, mode))
            }
            (None, None) => unreachable!("same(ao, to) already handled both-None"),
        }
    }
}
