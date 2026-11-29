//! What is not committed when a flow branch is finished: it goes along
//! as it does through the switch and the merge a finish stands for, and
//! refuses the finish where one of them would write over it.

use super::super::merge::MergeOutcome;
use super::super::*;

impl NativeRepo<'_> {
    /// The index a switch from where the command runs to `commit` leaves,
    /// with what is staged kept; refused where the switch is.
    pub(super) fn switched_to(&self, commit: ObjectId) -> Res<Vec<WorkEntry>> {
        Ok(self.landed_on(&self.commit_entries(commit)?)?.1)
    }

    /// The index as it is, and as the finish leaves it once HEAD is at the
    /// tree of `entries`, with what is staged kept; refused where that
    /// writes over what is not committed.
    pub(super) fn landed_on(&self, entries: &[WorkEntry]) -> Res<(Vec<WorkEntry>, Vec<WorkEntry>)> {
        let (head, old) = (self.head_entries()?, index_entries(&self.index()?));
        let kept = self.carry(&head, entries, &old, &switch::SWITCH)?.0;
        Ok((old, kept))
    }

    /// What a finish makes of `into`, at `ours`, when `theirs` is merged
    /// into it: the commit and its tree. Always a merge commit, as
    /// `git merge --no-ff` makes one, unless `ours` already has `theirs`.
    /// `index` is what is staged where the merge is made: a merge that
    /// would write over what is not committed is refused as `alt merge`
    /// refuses it.
    pub(super) fn flow_merge(
        &mut self,
        sides: (ObjectId, ObjectId),
        (label, into): (&str, &str),
        index: &[WorkEntry],
        conflicts: impl FnOnce() -> String,
    ) -> Res<(ObjectId, Vec<WorkEntry>)> {
        let ours = sides.0;
        match self.compute_merge_beside(sides, (label, into), index)? {
            MergeOutcome::UpToDate => Ok((ours, self.commit_entries(ours)?)),
            MergeOutcome::FastForward(commit) => Ok((commit, self.commit_entries(commit)?)),
            MergeOutcome::Merged { commit, entries } => Ok((commit, entries)),
            MergeOutcome::Conflicted(_) => Err(conflicts().into()),
        }
    }
}
