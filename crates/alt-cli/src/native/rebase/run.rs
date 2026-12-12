//! The steps of a rebase that are shell commands, and a commit that is
//! replayed by stepping onto it.

use super::super::sequence_editor::Action;
use super::super::*;
use super::state::Step;

/// Refuses, in git's words, a command that cannot be a step.
pub(super) fn ensure_commands(commands: &[String]) -> Res<()> {
    for command in commands {
        let said = if command.trim().is_empty() {
            "error: empty exec command\n"
        } else if command.contains('\n') {
            "error: exec commands cannot contain newlines\n"
        } else {
            continue;
        };
        return Err(said::refused(said, 1));
    }
    Ok(())
}

/// The steps of `todo` with `commands` after each commit that is made,
/// as git lists them.
pub(super) fn steps(todo: Vec<Step>, commands: &[String]) -> Vec<Step> {
    let run = || commands.iter().cloned().map(Step::Run);
    let mut steps = Vec::new();
    let mut made = false;
    for step in todo {
        // a commit that melds into the one before is part of it
        let joins =
            matches!(step, Step::Replay(action, _) if action.melds() || action == Action::Drop);
        if made && !joins {
            steps.extend(run());
            made = false;
        }
        made |= step.made().is_some();
        steps.push(step);
    }
    if made {
        steps.extend(run());
    }
    steps
}

impl NativeRepo<'_> {
    /// Runs `step` as [`run_step`](Self::run_step) does. One that is
    /// refused is told with what is still under way: nothing of the
    /// step was done.
    pub(super) fn step(
        &mut self,
        state: &mut super::RebaseState,
        step: Step,
        json: bool,
        out: &mut impl Write,
    ) -> Res<Option<bool>> {
        let still = "the rebase is still in progress, and this step of it is yet to be made: \
                     `alt rebase --continue` makes it once what is named is out of the way, `alt \
                     rebase --skip` passes it over, and `alt rebase --abort` gives the rebase up";
        let (left, listed) = (state.todo.len(), super::state::listed(&step));
        let ran = self.run_step(state, step, json, out);
        ran.map_err(|refused| {
            let refusal = refused.downcast_ref::<crate::machine::Failure>();
            if refusal.is_some_and(|refusal| refusal.outcome == "not_applied")
                && let Err(unkept) = self.note_step_refused(state, left, &listed)
            {
                return unkept;
            }
            said::hinted(refused, still)
        })
    }

    /// Whether `commit` is the child of `head` alone, so that replaying
    /// it there makes it again.
    pub(super) fn stands_on(&self, commit: ObjectId, head: ObjectId) -> Res<bool> {
        Ok(self.commit_parents(commit)? == [head])
    }

    /// Has the rebase stand on `commit` in place of `head`, with its
    /// files: a commit replayed onto its own parent is the commit itself,
    /// as git fast-forwards to it, and a reset goes where it names; the
    /// log tells the move by `verb`.
    pub(super) fn step_onto(
        &mut self,
        (head, commit): (ObjectId, ObjectId),
        verb: &str,
    ) -> Res<()> {
        let onto = RefChange {
            name: self.scratch_ref(),
            old: Some(RefTarget::Oid(head)),
            new: Some(RefTarget::Oid(commit)),
        };
        let old = index_entries(&self.index()?);
        let target = self.commit_entries(commit)?;
        self.commit_refs_checkout(verb, &[onto], &old, &target)?;
        Ok(())
    }

    /// Before a rebase goes on from a shell command it stopped for:
    /// refuses to where the index or the files hold changes, in git's
    /// words where the command was just run and left them.
    pub(super) fn ensure_left_clean(&self) -> Res<()> {
        let Err(dirty) = self.ensure_clean("rebase --continue") else {
            return Ok(());
        };
        let Some(command) = crate::exec_step::just_ran() else {
            return Err(dirty);
        };
        let said = format!(
            "error: execution succeeded: {command}\nbut left changes to your index and/or \
             working tree.\nCommit or stash your changes, and then run\n\n  \
             alt rebase --continue\n\n"
        );
        Err(said::refused(&said, 1))
    }
}
