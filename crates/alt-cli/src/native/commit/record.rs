//! Writing a commit and moving a branch to it.

use super::*;

impl NativeRepo<'_> {
    /// Stores a commit (signed when the sign policy asks for it) and moves
    /// `branch` from `old` to it, together with the commit's metadata note,
    /// in one ref transaction.
    pub(in crate::native) fn record_commit(
        &mut self,
        c: NewCommit<'_>,
        branch: &str,
        old: Option<ObjectId>,
        verb: &str,
        meta: &MetaInput,
    ) -> Res<ObjectId> {
        self.ensure_commit_allowed(old, c.tree)?;
        let bytes = build_commit_bytes(c.tree, c.parents, c.author, c.committer, c.message);
        let mut bytes = self.encoded(bytes)?;
        // when sign-policy is on and a sec key is on disk for
        // the principal, splice an `alt-sig` header into the commit and
        // rehash. The signed commit is the canonical commit from the
        // store's POV — there is no second "unsigned" stored.
        if let Some(signed) = self.maybe_sign_commit_bytes(&bytes)? {
            bytes = signed;
        }
        let commit = ObjectId::hash_object(self.store.algo()?, ObjectKind::Commit, &bytes);
        let note = self.meta_for(&String::from_utf8_lossy(c.message), c.tree, c.parents, meta)?;
        let move_branch = RefChange {
            name: branch.to_owned(),
            old: old.map(RefTarget::Oid),
            new: Some(RefTarget::Oid(commit)),
        };
        let of = (commit, Some(&bytes[..]));
        let operation = self.commit_refs_with_note(verb, &[move_branch], of, &note, c.effects)?;
        if let Some(intent) = self.checkout_intent.clone() {
            self.apply_prepared_checkout(operation, &intent)?;
        }
        Ok(commit)
    }
}

/// The content of a commit about to be written.
pub(in crate::native) struct NewCommit<'a> {
    pub(in crate::native) effects: recovery::RefEffects,
    pub(in crate::native) tree: ObjectId,
    pub(in crate::native) parents: &'a [ObjectId],
    pub(in crate::native) author: &'a Sig<'a>,
    pub(in crate::native) committer: &'a Sig<'a>,
    pub(in crate::native) message: &'a [u8],
}
