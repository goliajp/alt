//! What is kept of a step of a rebase that was refused, beside the
//! state of the rebase: it tells `--skip` which step to pass.

use super::super::*;
use super::state::{RebaseState, listed};

impl NativeRepo<'_> {
    /// Forgets the step that was refused: it tells `--skip` which step
    /// to pass until the steps of the rebase are gone on with, and
    /// nothing after. So is one forgotten that a rebase left which an
    /// older alt ended, as the next begins.
    pub(super) fn forget_step_refused(&self) -> Res<()> {
        match std::fs::remove_file(self.step_refused_path()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    fn step_refused_path(&self) -> PathBuf {
        self.index_path.with_file_name("REBASE_REFUSED")
    }

    /// Where a rebase is, as what is kept of a step it refused is held
    /// against: the commit it stands on, and where it began and goes.
    fn stands_at(&self, state: &RebaseState) -> Res<String> {
        let (at, orig, onto) = (self.rebase_head()?, state.orig, state.onto);
        Ok(format!("{at} {orig} {onto}"))
    }

    /// Keeps that the step `refused`, as the list has it, was refused
    /// before the `left` that were to follow it, with the rebase where
    /// it is. Nothing of the step was done, and the state is as the
    /// step before it left it: this is kept apart from it, as what
    /// tells `--skip` which step to pass.
    pub(super) fn note_step_refused(
        &self,
        state: &RebaseState,
        left: usize,
        refused: &str,
    ) -> Res<()> {
        let noted = format!("{} {left}\n{refused}\n", self.stands_at(state)?);
        Ok(recovery::durable_write(
            &self.step_refused_path(),
            noted.as_bytes(),
        )?)
    }

    /// Where in the list of `state` the step is that was refused, where
    /// one was, the rebase has not moved since, and the list still has
    /// that step there. What is kept of a step the list has no more, a
    /// `--skip` cut short having taken it out, is forgotten.
    pub(super) fn step_refused_here(&self, state: &RebaseState) -> Res<Option<usize>> {
        let noted = match std::fs::read_to_string(self.step_refused_path()) {
            Ok(noted) => noted,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let (first, refused) = noted.split_once('\n').unwrap_or((&noted, ""));
        let left = first.strip_prefix(&self.stands_at(state)?);
        let left: Option<usize> = left.and_then(|left| left.trim().parse().ok());
        let at = left.and_then(|left| state.todo.len().checked_sub(left + 1));
        let there = at.filter(|at| listed(&state.todo[*at]) == refused.trim_end());
        if there.is_none() {
            self.forget_step_refused()?;
        }
        Ok(there)
    }
}
