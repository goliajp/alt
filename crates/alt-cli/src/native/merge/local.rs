//! What is not committed, and a merge that would write over it.

use std::collections::{HashMap, HashSet};

use super::*;

/// The paths a merge writes at, each with whether it leaves a file there.
pub(super) type Written = Vec<(BString, bool)>;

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
    let come = entries
        .iter()
        .filter(differs)
        .map(|e| (e.path.clone(), true));
    let leave = old.iter().filter(|w| !now.contains_key(&w.path));
    come.chain(leave.map(|w| (w.path.clone(), false))).collect()
}

/// What a merge that resolved to `resolved` writes over the index `old`.
pub(super) fn resolved(old: &[WorkEntry], resolved: &[Resolved]) -> Written {
    let was = by_path(old);
    let untouched = |r: &&Resolved| match (&r.entry, was.get(&r.path)) {
        _ if r.conflicted => false,
        (Some(e), Some(was)) => e.oid == was.oid && e.mode == was.mode,
        (now, was) => now.is_none() && was.is_none(),
    };
    let writes = resolved.iter().filter(|r| !untouched(r));
    let file = |r: &Resolved| r.worktree.is_some() || r.entry.is_some();
    writes.map(|r| (r.path.clone(), file(r))).collect()
}

/// Refuses, as git does, a merge that needs a commit while anything is
/// staged: the paths on one line.
fn refuse_staged(staged: &[alt_worktree::Staged]) -> Res<()> {
    if staged.is_empty() {
        return Ok(());
    }
    let paths: Vec<String> = staged.iter().map(|s| s.path.to_string()).collect();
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
    /// file nothing tracks stands in the place of one it brings.
    pub(super) fn ensure_merge_keeps(&self, written: Written) -> Res<()> {
        let words = &switch::MERGE;
        let state = self.tree_state(alt_worktree::Untracked::No)?;
        refuse_staged(&state.staged)?;
        // what a submodule has checked out is nothing a merge writes over
        let changed = state.delta.changed.iter().filter(|w| w.mode != 0o160000);
        let dirty: HashSet<&BString> = changed.map(|w| &w.path).collect();
        let tracked = |path: &BString| state.snapshot.find(path).is_some();
        let leaving = || written.iter().filter(|w| !w.1).map(|w| &w.0);
        let (mut lost, mut in_the_way) = (Vec::new(), Vec::new());
        for (path, comes) in &written {
            if dirty.contains(path) {
                lost.push(path.clone());
            } else if *comes
                && !tracked(path)
                && self
                    .abs(path)?
                    .symlink_metadata()
                    .is_ok_and(|m| !m.is_dir())
                && !self.respells(path, leaving())?
            {
                in_the_way.push(path.clone());
            }
        }
        let mut said = String::new();
        for (what, paths, advice) in [
            (
                "Your local changes to the following files",
                &mut lost,
                words.commit_first,
            ),
            (
                "The following untracked working tree files",
                &mut in_the_way,
                words.move_first,
            ),
        ] {
            paths.sort();
            if !paths.is_empty() {
                said.push_str(&said::overwritten(what, paths, words.verb, advice));
            }
        }
        match said.is_empty() {
            true => Ok(()),
            false => Err(said::refused(&format!("{said}Aborting\n{FAILED}"), 2)),
        }
    }
}
