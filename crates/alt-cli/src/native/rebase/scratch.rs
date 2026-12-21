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

    fn leave_rebase_refs(&self, head: RefTarget) -> Vec<RefChange> {
        let scratch = self.scratch_ref();
        let old = self.store.refs.get(&self.head_ref).cloned();
        let moved = (old.as_ref() != Some(&head)).then(|| RefChange {
            name: self.head_ref.clone(),
            old,
            new: Some(head),
        });
        let dropped = self.store.refs.get(&scratch).cloned().map(|at| RefChange {
            name: scratch,
            old: Some(at),
            new: None,
        });
        moved.into_iter().chain(dropped).collect()
    }

    /// HEAD goes back to where the rebase began; the scratch ref is dropped
    /// even where a checkout has already taken HEAD back.
    pub(super) fn way_back(&self, state: &RebaseState) -> Vec<RefChange> {
        let back = match state.detached {
            Some(at) => RefTarget::Oid(at),
            None => RefTarget::Symbolic(state.branch.clone()),
        };
        self.leave_rebase_refs(back)
    }

    /// Quit leaves the actual checkout in place, detaching only where
    /// HEAD still follows the scratch ref that is about to go away.
    pub(super) fn quit_rebase_refs(&self) -> Res<Vec<RefChange>> {
        let head = self
            .store
            .refs
            .get(&self.head_ref)
            .ok_or("HEAD is missing")?;
        let kept = match head {
            RefTarget::Symbolic(on) if on == &self.scratch_ref() => {
                RefTarget::Oid(self.rebase_head()?)
            }
            head => head.clone(),
        };
        Ok(self.leave_rebase_refs(kept))
    }
}
