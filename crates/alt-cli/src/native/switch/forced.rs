//! A switch that throws away what is not committed, as git's `-f` and
//! `--discard-changes` do: the index and the files become those of the
//! commit switched to.

use std::collections::{BTreeSet, HashMap};

use super::super::tree_edit::{self, TreeEdit};
use super::*;

/// What a switch does with what is not committed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Local {
    /// carried to the commit switched to, and the switch refused where
    /// it would be lost
    Carried,
    /// thrown away; a file nothing tracks that stands where the commit
    /// has one refuses the switch (`switch --discard-changes`)
    Discarded,
    /// thrown away with any file in the way and any conflict, and the
    /// merge, cherry-pick or revert that stopped here given up (`-f`)
    Forced,
}

impl NativeRepo<'_> {
    /// Makes the index and the files those of `target`, the entries of
    /// the commit switched to, with the ref changes `refs`, as one
    /// operation.
    pub(super) fn discard_to(
        &mut self,
        refs: &[RefChange],
        target: &[WorkEntry],
        local: Local,
    ) -> Res<()> {
        let index = self.index()?;
        if local == Local::Discarded {
            self.ensure_nothing_untracked_in_the_way(&index, target)?;
        }
        let wanted: HashMap<&BString, &WorkEntry> =
            target.iter().map(|entry| (&entry.path, entry)).collect();
        let mut edit = TreeEdit {
            index: tree_edit::fresh(target),
            files: Vec::new(),
            whole: true,
        };
        for path in self.paths_off(&index, target)? {
            edit.write(&path, wanted.get(&path).copied());
        }
        if local == Local::Forced {
            // as git: a rebase that stopped is not given up
            self.finish_merge()?;
            self.clear_cherry_pick()?;
            self.plan_state("REVERT_STATE", None)?;
        }
        self.apply_edit("switch", refs, edit)?;
        self.settle_state()
    }

    /// Refuses, in git's words, where a file nothing tracks stands at a
    /// path `target` has and the index does not: the first such path.
    fn ensure_nothing_untracked_in_the_way(&self, index: &Index, target: &[WorkEntry]) -> Res<()> {
        let staged: BTreeSet<&BString> = index.entries.iter().map(|e| &e.path).collect();
        let state = self.tree_state(alt_worktree::Untracked::All)?;
        let untracked: BTreeSet<&BString> = state.delta.untracked.iter().collect();
        let mut coming = target
            .iter()
            .map(|e| &e.path)
            .filter(|p| !staged.contains(p));
        match coming.find(|path| untracked.contains(path)) {
            Some(path) => {
                let said = format!(
                    "error: Untracked working tree file '{path}' would be overwritten by merge.\n"
                );
                Err(said::refused(&said, 128))
            }
            None => Ok(()),
        }
    }

    /// git's warning, after it has said where HEAD is, of a cherry-pick
    /// or a revert that `-f` gave up; nothing where `quiet`.
    pub(super) fn say_given_up(
        &self,
        kind: Option<in_progress::OperationKind>,
        quiet: bool,
    ) -> Res<()> {
        use in_progress::OperationKind;
        let said = match kind {
            Some(OperationKind::CherryPick) => "warning: cancelling a cherry picking in progress\n",
            Some(OperationKind::Revert) => "warning: cancelling a revert in progress\n",
            _ => return Ok(()),
        };
        if !quiet {
            crate::diagnostics::emit(said.as_bytes())?;
        }
        Ok(())
    }
}
