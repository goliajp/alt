//! What the words of a command line name: a commit, or a file.

use super::super::*;

impl NativeRepo<'_> {
    /// The commit `rev` names, `HEAD` being that of this workspace; `None`
    /// where it names nothing.
    pub(in crate::native) fn commit_named(&self, rev: &str) -> Res<Option<ObjectId>> {
        let spec = pathspec::at_head(&self.head_ref, rev);
        let repo = self.store.git_view()?;
        let Some(named) = repo.rev_parse(&spec)? else {
            return Ok(None);
        };
        let (commit, object) = repo.peel(named)?;
        Ok((object.kind == ObjectKind::Commit).then_some(commit))
    }

    /// Whether `rev` names a commit.
    pub fn names_commit(&self, rev: &str) -> Res<bool> {
        Ok(self.commit_named(rev)?.is_some())
    }

    /// Whether a file is there by the name `word`, read as a path from
    /// where the command runs.
    pub fn file_named(&self, word: &str) -> Res<bool> {
        let spec = pathspec::Spec::parse(&self.root, &self.prefix, word)?;
        Ok(self.root.join(&spec.path).symlink_metadata().is_ok())
    }

    /// What tells the words of a command line apart here: a word that
    /// names a commit, and one that names a file.
    pub fn tells(
        &self,
    ) -> crate::rev_or_path::Tells<impl Fn(&str) -> Res<bool> + '_, impl Fn(&str) -> Res<bool> + '_>
    {
        crate::rev_or_path::Tells {
            revision: |word: &str| self.names_commit(word),
            file: |word: &str| self.file_named(word),
        }
    }
}
