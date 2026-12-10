//! What a symbolic ref points to, on either backend.

use alt_bytes::BString;
use alt_git_refs::RefTarget;

use crate::{Backend, RepoError, Repository};

impl Repository {
    /// The short name of the branch the symbolic ref `head` names, if
    /// it names one.
    pub fn branch_of(&self, head: &str) -> Result<Option<BString>, RepoError> {
        Ok(self.symbolic_target(head)?.and_then(|name| {
            let short = name.strip_prefix(b"refs/heads/")?;
            Some(BString::from(short.to_vec()))
        }))
    }

    /// The ref the symbolic ref `name` points to, one step on; `None`
    /// where `name` is no symbolic ref.
    pub fn symbolic_target(&self, name: &str) -> Result<Option<BString>, RepoError> {
        Ok(match &self.backend {
            Backend::Git { refs, .. } => match refs.read(name)? {
                Some(RefTarget::Symbolic(target)) => Some(target),
                _ => None,
            },
            Backend::Alt(alt) => match alt.refs()?.get(name) {
                Some(alt_refs::RefTarget::Symbolic(target)) => {
                    Some(BString::from(target.as_bytes().to_vec()))
                }
                _ => None,
            },
        })
    }
}
