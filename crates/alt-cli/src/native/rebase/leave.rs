//! Going back into a rebase that stopped: on with it, without the step
//! it stopped at, or out of it.

use super::super::in_progress::{Entry, Sequence, Stands};
use super::super::sequence_editor::Action;
use super::super::*;
use super::RebaseState;
use super::steps::{ABORTED, Made, QUIT};

const STILL: &str = "the rebase is still in progress: `alt rebase --quit` leaves it with the \
                     index and the files as they are";

impl NativeRepo<'_> {
    /// The rebase under way with what it remembers, once `entry` may go
    /// back into it; `None` where it has said why it may not.
    fn entered_rebase(
        &self,
        entry: Entry,
        out: &mut impl Write,
    ) -> Res<Option<(RebaseState, bool)>> {
        let state = self.rebase_state()?;
        let verb = match entry {
            Entry::Continue => Some("rebase --continue"),
            Entry::Skip => Some("rebase --skip"),
            Entry::Abort => Some("rebase --abort"),
            Entry::Quit => None,
        };
        if let (Some(state), Some(verb)) = (&state, verb) {
            state
                .check_origin(self.store.refs.get(&state.branch), verb)
                .map_err(|why| {
                    said::hinted(
                        crate::machine::Failure::refusal("precondition_failed", why).into(),
                        STILL,
                    )
                })?;
            if matches!(entry, Entry::Continue | Entry::Skip)
                && self.store.refs.get(&self.head_ref)
                    != Some(&RefTarget::Symbolic(self.scratch_ref()))
            {
                let why = format!("{verb}: HEAD no longer points to the rebase scratch ref");
                return Err(said::hinted(
                    crate::machine::Failure::refusal("precondition_failed", why).into(),
                    STILL,
                ));
            }
        }
        let stands = match &state {
            None => Stands::Nowhere,
            Some(state) if state.current.is_some() || state.merging.is_some() => Stands::Open,
            Some(_) => Stands::Concluded,
        };
        let waiting = self.enter(Sequence::Rebase, entry, stands, out)?;
        Ok(waiting.zip(state).map(|(w, state)| (state, w.staged)))
    }

    /// `alt rebase --continue`: commit the resolved step, then go on.
    /// What was staged after a commit of the user concluded the step is
    /// committed as git commits it: as the step again.
    pub fn rebase_continue(&mut self, json: bool, out: &mut impl Write) -> Res<bool> {
        if let Some(state) = self.rebase_state()? {
            self.committer()?;
            // stopped for a shell command: what it left is said of it
            if state.ran {
                self.ensure_left_clean()?;
            }
        }
        let Some((mut state, staged)) = self.entered_rebase(Entry::Continue, out)? else {
            return Ok(true);
        };
        let head_tree = self.commit_tree(self.rebase_head()?)?;
        if let Some((action, commit)) = state.current {
            let tree = self.staged_tree(Some(head_tree))?;
            if tree == head_tree && !action.melds() {
                return Err(
                    "rebase --continue: no changes staged; if nothing is left of \
                            this commit, run `alt rebase --skip`"
                        .into(),
                );
            }
            state.current = None;
            self.save_rebase_state(&state)?;
            self.apply_step(action, commit, tree, Made::continued(state.fresh_dates))?;
        } else if let Some((commit, theirs)) = state.merging {
            let tree = self.staged_tree(Some(head_tree))?;
            state.merging = None;
            self.save_rebase_state(&state)?;
            let made = Made::continued(state.fresh_dates);
            self.record_merge_again(commit, theirs, tree, made)?;
        } else if let Some((_, commit)) = state.concluded
            && staged
        {
            let tree = self.staged_tree(Some(head_tree))?;
            state.concluded = None;
            self.save_rebase_state(&state)?;
            let made = Made::continued(state.fresh_dates);
            self.apply_step(Action::Pick, commit, tree, made)?;
        }
        // what a step that follows stages is not taken for what was
        // staged after the commit of the user, should it be cut short
        if state.concluded.take().is_some() {
            self.save_rebase_state(&state)?;
        }
        state.ran = false;
        self.run_rebase(state, json, out)
    }

    /// `alt rebase --skip`: drop the stopped step, or the one that was
    /// refused and is yet to be made, and go on. Git resets hard here
    /// and loses what is not staged; alt refuses where a file that is
    /// not in conflict holds such a change.
    pub fn rebase_skip(&mut self, json: bool, out: &mut impl Write) -> Res<bool> {
        // the steps that follow are committed by whoever skips this one
        if self.rebase_in_progress() {
            self.committer()?;
        }
        let Some((mut state, _)) = self.entered_rebase(Entry::Skip, out)? else {
            return Ok(true);
        };
        let head = self.rebase_head()?;
        let open = state.current.is_some() || state.merging.is_some() || state.ran;
        if !open
            && state.concluded.is_none()
            && let Some(refused) = self.step_refused_here(&state)?
        {
            // the steps before it that the state still lists made no commit;
            // git lists the one refused among those done
            let refused = state.todo.remove(refused);
            state.done.push(refused);
        }
        (state.current, state.merging, state.ran) = (None, None, false);
        state.concluded = None;
        self.save_rebase_state(&state)?;
        self.reset_worktree_to(head)?;
        self.settle_state()?;
        self.run_rebase(state, json, out)
    }

    /// `alt rebase --abort`: back to the commit the rebase began at. The
    /// starting branch must still point to that commit. Uncommitted
    /// tracked changes are reset and an undo brings them back.
    pub fn rebase_abort(&mut self, out: &mut impl Write) -> Res<()> {
        let Some((state, _)) = self.entered_rebase(Entry::Abort, out)? else {
            return Ok(());
        };
        self.ensure_none_stands_back(state.orig)?;
        let moved = self.way_back(&state);
        self.clear_rebase_state()?;
        let check = |refs: &std::collections::BTreeMap<_, _>, _: &[RefChange]| {
            state.check_origin(refs.get(&state.branch), "rebase --abort")
        };
        let reset = self.reset_hard_with(state.orig, ABORTED, &moved, &check);
        reset.map_err(|refused| said::hinted(refused, STILL))?;
        self.settle_state()?;
        self.forget_step_refused()
    }

    /// Refuses, as git does, to give a rebase up where a file nothing
    /// tracks stands at a path the commit `orig` it goes back to has:
    /// what is not committed in a tracked file goes, and such a file
    /// does not.
    fn ensure_none_stands_back(&self, orig: ObjectId) -> Res<()> {
        let reset = switch::Words {
            verb: "reset",
            commit_first: "",
            move_first: "Please move or remove them before you reset.",
        };
        // a path in conflict is one the index has, whatever its stages
        let entry = |e: &IndexEntry| WorkEntry {
            path: e.path.clone(),
            oid: e.oid,
            mode: e.mode,
        };
        let mut old: Vec<WorkEntry> = self.index()?.entries.iter().map(entry).collect();
        old.dedup_by(|next, first| next.path == first.path);
        let back = self.commit_entries(orig)?;
        let last = format!("fatal: could not move back to {orig}\n");
        let stands = self.ensure_none_stands_or(&old, &back, &reset, (&last, 128));
        let still = "the rebase is still in progress";
        stands.map_err(|refused| said::hinted(refused, still))
    }

    /// `alt rebase --quit`: the rebase is forgotten, with the index and
    /// the files as they are, and HEAD where it got to, detached if it
    /// was still on the scratch ref.
    pub fn rebase_quit(&mut self, out: &mut impl Write) -> Res<()> {
        let Some(_) = self.entered_rebase(Entry::Quit, out)? else {
            return Ok(());
        };
        let moved = self.quit_rebase_refs()?;
        self.clear_rebase_state()?;
        if !moved.is_empty() {
            self.commit_refs(QUIT, &moved)?;
        }
        self.settle_state()?;
        self.forget_step_refused()?;
        Ok(())
    }
}
