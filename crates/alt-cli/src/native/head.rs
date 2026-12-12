//! Where HEAD stands: on a branch, or detached at a commit.

use super::*;

/// The name typed for where HEAD goes, which its log tells it by. A
/// checkout that detaches HEAD keeps it in the context of its ref
/// transaction; a reset or a merge in a key of the actor, which an older
/// build passes over where it refuses a field of the context it does not
/// know.
pub(super) enum HeadTo {
    Detached(String),
    Moved(String),
}

impl HeadTo {
    /// What the context of the transaction keeps.
    pub(super) fn detached(&self) -> Option<String> {
        match self {
            HeadTo::Detached(name) => Some(name.clone()),
            HeadTo::Moved(_) => None,
        }
    }

    /// What the actor of the transaction ends with.
    pub(super) fn of_actor(&self) -> Option<String> {
        match self {
            HeadTo::Moved(name) => Some(alt_repo::reflog::typed::to_key(name)),
            HeadTo::Detached(_) => None,
        }
    }
}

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

    /// Where HEAD stands as git reads it: one a rebase or a bisect holds
    /// is where git has HEAD then.
    pub(in crate::native) fn head_at(&self) -> Res<Option<alt_repo::symbolic::HeadAt>> {
        Ok(self.store.git_view()?.head_at(&self.head_ref)?)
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

    /// Runs `then` with its ref transactions telling HEAD's log the name
    /// `to` typed for where HEAD goes.
    pub(super) fn heading_to<T>(
        &mut self,
        to: HeadTo,
        then: impl FnOnce(&mut Self) -> Res<T>,
    ) -> Res<T> {
        self.head_to = Some(to);
        let done = then(self);
        self.head_to = None;
        done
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
