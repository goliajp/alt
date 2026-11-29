//! What is not committed, and a merge that would write over it.

use std::collections::{HashMap, HashSet};

use super::run::Plan;
use super::*;

/// A path a merge writes at.
pub(super) struct Wrote {
    path: BString,
    /// it leaves a file or a submodule there
    comes: bool,
    submodule: bool,
}

/// The paths a merge writes at.
pub(super) type Written = Vec<Wrote>;

/// git's last line where a merge that needs a commit gives up.
const FAILED: &str = "Merge with strategy ort failed.\n";

fn by_path(entries: &[WorkEntry]) -> HashMap<&BString, &WorkEntry> {
    entries.iter().map(|e| (&e.path, e)).collect()
}

/// What a merge whose tree is `entries` writes over the index `old`.
pub(super) fn written(old: &[WorkEntry], entries: &[WorkEntry]) -> Written {
    let (was, now) = (by_path(old), by_path(entries));
    let differs = |e: &&WorkEntry| {
        let had = was.get(&e.path);
        had.is_none_or(|w| w.oid != e.oid || w.mode != e.mode)
    };
    let come = entries.iter().filter(differs).map(|e| Wrote {
        path: e.path.clone(),
        comes: true,
        submodule: e.mode == 0o160000,
    });
    let leave = old.iter().filter(|w| !now.contains_key(&w.path));
    let leave = leave.map(|w| Wrote {
        path: w.path.clone(),
        comes: false,
        submodule: false,
    });
    come.chain(leave).collect()
}

/// What a merge that resolved to `resolved` writes over the index `old`.
pub(super) fn resolved<'r>(
    old: &[WorkEntry],
    resolved: impl IntoIterator<Item = &'r Resolved>,
) -> Written {
    let was = by_path(old);
    let untouched = |r: &&Resolved| match (&r.entry, was.get(&r.path)) {
        _ if r.conflicted => false,
        (Some(e), Some(was)) => e.oid == was.oid && e.mode == was.mode,
        (now, was) => now.is_none() && was.is_none(),
    };
    let writes = resolved.into_iter().filter(|r| !untouched(r));
    let wrote = |r: &Resolved| Wrote {
        path: r.path.clone(),
        comes: r.worktree.is_some() || r.entry.is_some(),
        submodule: r.entry.as_ref().is_some_and(|e| e.mode == 0o160000),
    };
    writes.map(wrote).collect()
}

/// Refuses, as git does, a merge that needs a commit while anything is
/// staged: the paths on one line.
fn refuse_staged(staged: &[BString]) -> Res<()> {
    if staged.is_empty() {
        return Ok(());
    }
    let paths: Vec<String> = staged.iter().map(|path| path.to_string()).collect();
    let said = format!(
        "error: Your local changes to the following files would be overwritten by \
         merge:\n  {}\n{FAILED}",
        paths.join(" ")
    );
    Err(said::refused(&said, 2))
}

impl NativeRepo<'_> {
    /// Refuses a merge while one before it waits for its commit, in
    /// git's words.
    pub(super) fn ensure_merge_concluded(&self) -> Res<()> {
        if self.index()?.entries.iter().any(|e| e.stage() > 0) {
            let said = "error: Merging is not possible because you have unmerged files.\n\
                        hint: Fix them up in the work tree, and then use 'alt add/rm <file>'\n\
                        hint: as appropriate to mark resolution and make a commit.\n\
                        fatal: Exiting because of an unresolved conflict.\n";
            return Err(said::refused(said, 128));
        }
        if self.merge_head()?.is_some() {
            let said = "fatal: You have not concluded your merge (MERGE_HEAD exists).\n\
                        Please, commit your changes before you merge.\n";
            return Err(said::refused(said, 128));
        }
        Ok(())
    }

    /// Refuses, as git does and before anything is stored, a merge that
    /// needs a commit and writes at `written`: where anything is staged,
    /// where a file it writes has a change that is not staged, and where a
    /// file nothing tracks and nothing ignores stands in the place of one
    /// it brings, or of a directory it needs, or in a directory it makes a
    /// file of.
    pub(super) fn ensure_merge_keeps(
        &self,
        written: Written,
        staged: Option<Vec<BString>>,
    ) -> Res<()> {
        let words = &switch::MERGE;
        let state = self.tree_state(alt_worktree::Untracked::No)?;
        let here = || state.staged.iter().map(|s| s.path.clone()).collect();
        refuse_staged(&staged.unwrap_or_else(here))?;
        // what a submodule has checked out is nothing a merge writes over
        let changed = state.delta.changed.iter().filter(|w| w.mode != 0o160000);
        let dirty: HashSet<&BString> = changed.map(|w| &w.path).collect();
        let tracked = |path: &[u8]| state.snapshot.find(&BString::from(path)).is_some();
        let mut lost: Vec<BString> = written
            .iter()
            .map(|w| &w.path)
            .filter(|path| dirty.contains(path))
            .cloned()
            .collect();
        let standing = self.standing_at(&written, &dirty, &tracked)?;
        lost.sort();
        // in the order git names them in
        let mut said = String::new();
        if !lost.is_empty() {
            let what = "Your local changes to the following files";
            said.push_str(&said::overwritten(
                what,
                &lost,
                words.verb,
                words.commit_first,
            ));
        }
        said.push_str(&said::standing(&standing, words));
        match said.is_empty() {
            true => Ok(()),
            false => Err(said::refused(&format!("{said}Aborting\n{FAILED}"), 2)),
        }
    }

    /// What nothing tracks that stands where a merge writes at `written`,
    /// but at the paths `dirty`, which stop it by themselves.
    fn standing_at(
        &self,
        written: &Written,
        dirty: &HashSet<&BString>,
        tracked: &dyn Fn(&[u8]) -> bool,
    ) -> Res<checkout_plan::Standing> {
        let leaving = written.iter().filter(|w| !w.comes).map(|w| &w.path);
        let leaving: Vec<&BString> = leaving.collect();
        let come = written
            .iter()
            .filter(|w| w.comes && !dirty.contains(&w.path));
        // a submodule comes where its directory is, whatever that holds
        let in_place = |w: &&Wrote| w.submodule && self.abs(&w.path).is_ok_and(|at| at.is_dir());
        let come = come.filter(|w| !in_place(w)).map(|w| &w.path);
        let mut standing = self.standing_where(come, tracked, &leaving)?;
        standing.files.sort();
        standing.directories.sort();
        Ok(standing)
    }

    /// Refuses, before anything is written, what resolved to `resolved`
    /// over the index `old` where a file nothing tracks and nothing
    /// ignores stands in its way: in the words git has for a merge, which
    /// a pick, a revert and a stash brought back are to it, then `tail`,
    /// and with `code`.
    pub(in crate::native) fn ensure_resolved_free<'r>(
        &self,
        old: &[WorkEntry],
        resolved: impl IntoIterator<Item = &'r Resolved>,
        tail: &str,
        code: u8,
    ) -> Res<()> {
        let was = by_path(old);
        let tracked = |path: &[u8]| was.contains_key(&BString::from(path));
        let written = self::resolved(old, resolved);
        let standing = self.standing_at(&written, &HashSet::new(), &tracked)?;
        let said = said::standing(&standing, &switch::MERGE);
        match said.is_empty() {
            true => Ok(()),
            false => Err(said::refused(&format!("{said}Aborting\n{tail}"), code)),
        }
    }

    /// Plans, for a command that applies the outcome itself as the atomic
    /// `flow finish` does, the merge into `ours` of a commit that has
    /// `tips` behind it, and the tree `entries` where it is not stored
    /// yet. No commit is stored for it. `index` is what is staged where
    /// the merge is made, which need not be where the command runs: what
    /// it has that `ours` has not is staged there, and a merge that would
    /// write over what is not committed is refused as
    /// [`ensure_merge_keeps`](Self::ensure_merge_keeps) refuses it.
    pub(in crate::native) fn plan_merge_beside(
        &mut self,
        ours: ObjectId,
        (tips, entries): (&[ObjectId], Option<&[WorkEntry]>),
        label: &str,
        index: &[WorkEntry],
    ) -> Res<Plan> {
        let plan = self.plan_over(ours, tips, entries, label, FastForward::Never)?;
        let writes = match &plan {
            Plan::Theirs(entries) => written(index, entries),
            Plan::Resolved(merged) if !merged.iter().any(|r| r.conflicted) => {
                resolved(index, merged)
            }
            _ => return Ok(plan),
        };
        let staged = staged_over(&self.commit_entries(ours)?, index);
        self.ensure_merge_keeps(writes, Some(staged))?;
        Ok(plan)
    }
}

/// The paths the index `index` has otherwise than the tree `head`.
fn staged_over(head: &[WorkEntry], index: &[WorkEntry]) -> Vec<BString> {
    let (was, now) = (by_path(head), by_path(index));
    let same = |a: &WorkEntry, b: &WorkEntry| a.oid == b.oid && a.mode == b.mode;
    let changed = index
        .iter()
        .filter(|e| !was.get(&e.path).is_some_and(|w| same(w, e)));
    let gone = head.iter().filter(|e| !now.contains_key(&e.path));
    let mut staged: Vec<BString> = changed.chain(gone).map(|e| e.path.clone()).collect();
    staged.sort();
    staged
}
