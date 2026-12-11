//! Where HEAD stands: on a branch, or detached at a commit.

use super::*;

impl NativeRepo<'_> {
    /// Whether the advice `advice.<key>` is to be given: unless set false.
    pub fn advises(&self, key: &str) -> Res<bool> {
        let set = self.settings()?.get_bool("advice", None, key);
        Ok(set.transpose()?.unwrap_or(true))
    }

    /// Retarget HEAD to a symbolic ref (e.g. `refs/heads/develop`) — one
    /// ref tx, no working-tree touch. Used by clone when the remote's
    /// default branch isn't the init-default `main`.
    pub fn point_head_at(&mut self, target: &str) -> Res<()> {
        let head_ref = self.head_ref.clone();
        let old = self.store.refs.get(&head_ref).cloned();
        self.commit_refs(
            "switch",
            &[RefChange {
                name: head_ref,
                old,
                new: Some(RefTarget::Symbolic(target.to_owned())),
            }],
        )?;
        Ok(())
    }

    /// The ref a commit made here moves: the branch HEAD is on, or HEAD
    /// itself where it is detached at a commit.
    pub(super) fn head_branch(&self) -> Res<String> {
        match self.store.refs.get(&self.head_ref) {
            Some(RefTarget::Symbolic(b)) => Ok(b.clone()),
            Some(RefTarget::Oid(_)) => Ok(self.head_ref.clone()),
            None => Ok("refs/heads/main".to_owned()),
        }
    }

    /// Moves HEAD's symbolic target from `from` to `to` in one ref op.
    pub(super) fn move_head(&mut self, from: &str, to: &str) -> Res<()> {
        let old = self.store.refs.get(&self.head_ref).cloned();
        let head_ref = self.head_ref.clone();
        self.commit_refs_only(
            "switch",
            &[RefChange {
                name: head_ref,
                old: old.or_else(|| Some(RefTarget::Symbolic(from.to_owned()))),
                new: Some(RefTarget::Symbolic(to.to_owned())),
            }],
        )?;
        Ok(())
    }
}
