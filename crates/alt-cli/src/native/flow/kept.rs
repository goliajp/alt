//! What is not committed when a flow branch is finished: it goes along
//! as it does through the switch and the merge a finish stands for, and
//! refuses the finish where one of them would write over it. Every such
//! check is made before a merge commit is stored, and the files the
//! merges made of two sides are in one batch of objects until then: a
//! finish that is refused takes the batch back, and leaves no object
//! behind that nothing names.

use super::super::merge::{Brought, MergeOutcome, Plan};
use super::super::*;

/// A merge a finish has planned and not stored: into `ours`, of what
/// `label` names, on the branch `into`.
pub(super) struct Planned {
    /// where the objects ended before the finish planned its first merge
    begun: alt_odb::OdbCheckpoint,
    plan: Plan,
    ours: ObjectId,
    label: String,
    into: String,
}

/// The commit the first merge of a finish leaves its branch at, that of
/// the second where there is one, the index as it is, and as the finish
/// leaves it.
pub(super) type Landed = (ObjectId, Option<ObjectId>, Vec<WorkEntry>, Vec<WorkEntry>);

/// A merge planned, the tree it leaves, and the index it leaves where
/// it was made: what is staged there goes along as through a switch.
pub(super) type Merged = (Planned, Vec<WorkEntry>, Vec<WorkEntry>);

impl Planned {
    /// Whether it makes a commit: one that finds nothing to merge does not.
    pub(super) fn makes(&self) -> bool {
        !matches!(self.plan, Plan::UpToDate)
    }
}

impl NativeRepo<'_> {
    /// What a part of a finish came to; where it was refused, with the
    /// objects stored since `begun` taken back. Where none was, the
    /// store is as it was and is only let go of: a store that was cut
    /// back is read anew by all who have it open.
    fn or_unstored<T>(&mut self, begun: alt_odb::OdbCheckpoint, part: Res<T>) -> Res<T> {
        if part.is_err() {
            if self.store.odb.cursor()? != begun {
                self.store.odb.rewind(begun)?;
            }
            self.store.odb.flush_pending()?;
        }
        part
    }

    /// The index a switch from where the command runs to `commit` leaves,
    /// with what is staged kept; refused where the switch is.
    pub(super) fn switched_to(&self, commit: ObjectId) -> Res<Vec<WorkEntry>> {
        let (head, old) = (self.head_entries()?, index_entries(&self.index()?));
        let there = self.commit_entries(commit)?;
        Ok(self
            .carry(&head, &there, &old, &switch::SWITCH, switch::Apart::Here)?
            .0)
    }

    /// The index HEAD is left with as it goes on from the tree `from`,
    /// with `index` staged there, to the tree `to`, as a switch leaves
    /// it; refused where that writes over a change that is not staged.
    fn carried(
        &self,
        from: &[WorkEntry],
        to: &[WorkEntry],
        index: &[WorkEntry],
    ) -> Res<Vec<WorkEntry>> {
        self.carry_on(from, to, index, &switch::SWITCH)
    }

    /// What a finish makes of `into`, at `ours`, when a commit is merged
    /// into it that has `tips` behind it and, where it is itself only
    /// planned, the tree `brought`. Always a merge commit, as `git merge
    /// --no-ff` makes one, unless `ours` already has what is merged.
    /// `index` is what is staged where the merge is made: a merge that
    /// would write over what is not committed is refused as `alt merge`
    /// refuses it. The first merge of a finish: the objects it stores,
    /// and those of all that the finish plans after it, are one batch.
    pub(super) fn flow_plan(
        &mut self,
        ours: ObjectId,
        brought: (&[ObjectId], Option<&[WorkEntry]>),
        names: (&str, &str),
        index: &[WorkEntry],
        conflicts: impl FnOnce() -> String,
    ) -> Res<Merged> {
        let begun = self.store.odb.begin_batch()?;
        let planned = self.flow_planned(begun, ours, brought, names, index, conflicts);
        self.or_unstored(begun, planned)
    }

    fn flow_planned(
        &mut self,
        begun: alt_odb::OdbCheckpoint,
        ours: ObjectId,
        (tips, brought): (&[ObjectId], Option<&[WorkEntry]>),
        (label, into): (&str, &str),
        index: &[WorkEntry],
        conflicts: impl FnOnce() -> String,
    ) -> Res<Merged> {
        let plan = self.plan_merge_beside(ours, (tips, brought), label, index)?;
        let before = self.commit_entries(ours)?;
        let entries = match &plan {
            Plan::UpToDate => before.clone(),
            Plan::FastForward(commit) => self.commit_entries(*commit)?,
            Plan::Theirs(entries) => entries.clone(),
            Plan::Resolved(resolved) if resolved.iter().any(|r| r.conflicted) => {
                return Err(conflicts().into());
            }
            Plan::Resolved(resolved) => resolved.iter().filter_map(|r| r.entry.clone()).collect(),
        };
        let after = self.carried(&before, &entries, index)?;
        let (label, into) = (label.to_owned(), into.to_owned());
        let planned = Planned {
            begun,
            plan,
            ours,
            label,
            into,
        };
        Ok((planned, entries, after))
    }

    /// The merge back of what `first` makes of the target, which is at
    /// `tips[0]` and has `tips[1]` merged into it with the tree `made`
    /// and the index `after`, into the branch at `back`; none where that
    /// branch is at the target and nothing was merged into it. With the
    /// index the finish leaves.
    pub(super) fn flow_back(
        &mut self,
        (first, made, after): (&Planned, &[WorkEntry], Vec<WorkEntry>),
        tips: &[ObjectId; 2],
        back: ObjectId,
        names: (&str, &str),
        conflicts: impl FnOnce() -> String,
    ) -> Res<(Option<Planned>, Vec<WorkEntry>)> {
        if !first.makes() && tips[0] == back {
            return Ok((None, after));
        }
        let begun = first.begun;
        let then = (|| {
            let at_back = self.carried(made, &self.commit_entries(back)?, &after)?;
            // what the first merge makes is not stored yet: it has the
            // target and the topic behind it, and the tree planned
            let brought = match first.makes() {
                true => (&tips[..], Some(made)),
                false => (&tips[..1], None),
            };
            self.flow_planned(begun, back, brought, names, &at_back, conflicts)
        })();
        let (then, _, after) = self.or_unstored(begun, then)?;
        Ok((Some(then), after))
    }

    /// Stores the commit of `planned`, which merges `theirs`; the commit
    /// its branch is left at.
    fn flow_store(&mut self, planned: Planned, theirs: ObjectId) -> Res<ObjectId> {
        let brought = Brought::branch(&planned.label, theirs);
        let (plan, ours) = (planned.plan, planned.ours);
        match self.conclude_merge(plan, ours, &brought, &planned.into)? {
            MergeOutcome::UpToDate => Ok(ours),
            MergeOutcome::FastForward(commit) | MergeOutcome::Merged { commit, .. } => Ok(commit),
            MergeOutcome::Conflicted(_) => Err("a merge planned without conflict has one".into()),
        }
    }

    /// Makes the last checks of a finish that leaves the index `kept`, and
    /// only then stores its merges: `first`, of `theirs`, and `then` one
    /// of what `first` made.
    pub(super) fn flow_landed(
        &mut self,
        (first, theirs): (Planned, ObjectId),
        then: Option<Planned>,
        kept: Vec<WorkEntry>,
    ) -> Res<Landed> {
        let old = index_entries(&self.index()?);
        let stands = self.ensure_none_stands(&old, &kept, &switch::SWITCH);
        let checked = stands.and_then(|()| self.preflight_checkout(&old, &kept));
        self.or_unstored(first.begun, checked)?;
        self.store.odb.flush_pending()?;
        let made = self.flow_store(first, theirs)?;
        let back = match then {
            Some(then) => Some(self.flow_store(then, made)?),
            None => None,
        };
        Ok((made, back, old, kept))
    }
}
