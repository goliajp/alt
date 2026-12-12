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
    /// scratch ref and removing the state leaves it. HEAD that a forced
    /// checkout took off the scratch ref goes back too, as by git.
    pub(super) fn way_back(&self, state: &RebaseState) -> Res<Vec<RefChange>> {
        let back = match state.detached {
            Some(at) => RefTarget::Oid(at),
            None => RefTarget::Symbolic(state.branch.clone()),
        };
        let head = self.store.refs.get(&self.head_ref).cloned();
        let scratch = self.scratch_ref();
        match head {
            Some(RefTarget::Symbolic(on)) if on == scratch => self.scratch_left_for(back),
            head if head.as_ref() == Some(&back) => Ok(Vec::new()),
            head => {
                let moved = RefChange {
                    name: self.head_ref.clone(),
                    old: head,
                    new: Some(back),
                };
                let at = self.store.refs.resolve(&scratch)?;
                let dropped = at.map(|at| RefChange {
                    name: scratch,
                    old: Some(RefTarget::Oid(at)),
                    new: None,
                });
                Ok([moved].into_iter().chain(dropped).collect())
            }
        }
    }
}
