//! The ref a rebase carries the commits it makes on, and the way off it.

use super::super::*;
use super::RebaseState;

impl NativeRepo<'_> {
    /// The ref carrying the replayed commits while this workspace rebases.
    pub(in crate::native) fn scratch_ref(&self) -> String {
        format!("rebase/{}", self.workspace)
    }

    pub(in crate::native) fn rebase_head(&self) -> Res<ObjectId> {
        Ok(self
            .store
            .refs
            .resolve(&self.scratch_ref())?
            .ok_or("rebase: the scratch ref is missing")?)
    }

    /// The ref changes that point HEAD back at `branch` and drop the
    /// scratch ref, and move the branch where it is `moved`.
    pub(super) fn scratch_left(
        &self,
        branch: &str,
        moved: Option<(ObjectId, ObjectId)>,
    ) -> Res<Vec<RefChange>> {
        let mut changes = self.scratch_left_for(RefTarget::Symbolic(branch.to_owned()))?;
        changes.extend(moved.map(|(old, new)| RefChange {
            name: branch.to_owned(),
            old: Some(RefTarget::Oid(old)),
            new: Some(RefTarget::Oid(new)),
        }));
        Ok(changes)
    }

    /// The ref changes that point HEAD at `head` and drop the scratch ref.
    pub(super) fn scratch_left_for(&self, head: RefTarget) -> Res<Vec<RefChange>> {
        let scratch = self.scratch_ref();
        let at = self.store.refs.resolve(&scratch)?;
        Ok(vec![
            RefChange {
                name: self.head_ref.clone(),
                old: Some(RefTarget::Symbolic(scratch.clone())),
                new: Some(head),
            },
            RefChange {
                name: scratch,
                old: at.map(RefTarget::Oid),
                new: None,
            },
        ])
    }

    /// The way back where `state` began: HEAD on its branch again, or
    /// detached at the commit it was detached at; none where HEAD is
    /// there already, as an older alt cut short between leaving the
    /// scratch ref and removing the state leaves it.
    pub(super) fn way_back(&self, state: &RebaseState) -> Res<Vec<RefChange>> {
        let held = matches!(
            self.store.refs.get(&self.head_ref),
            Some(RefTarget::Symbolic(on)) if *on == self.scratch_ref()
        );
        match (held, state.detached) {
            (false, _) => Ok(Vec::new()),
            (true, Some(at)) => self.scratch_left_for(RefTarget::Oid(at)),
            (true, None) => self.scratch_left(&state.branch, None),
        }
    }
}
