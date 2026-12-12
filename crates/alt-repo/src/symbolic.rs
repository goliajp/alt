//! What a symbolic ref points to, on either backend, and where a head
//! ref stands as git reads it.
//!
//! While a rebase or a bisect of a workspace runs, its head ref points
//! at a scratch ref of the store's own (`rebase/<workspace>`,
//! `bisect/<workspace>`). git has HEAD detached then, at the commit that
//! scratch ref is at, but for a bisect that has checked nothing out yet,
//! which leaves HEAD where it was. Every read of a head goes by that.

use alt_bytes::BString;
use alt_git_codec::ObjectId;
use alt_git_refs::RefTarget;

use crate::{Backend, RepoError, Repository};

/// Where a head ref stands: on a branch (its full name, which may have
/// no commit yet), or detached at a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadAt {
    Branch(String),
    Detached(ObjectId),
}

/// Whether `target`, what a head ref points to, is the scratch ref a
/// rebase or a bisect holds the head on.
pub fn stands_apart(target: &str) -> bool {
    target.starts_with("rebase/") || target.starts_with("bisect/")
}

/// Where the head ref `head` of the native ref store `refs` stands, as
/// git reads it; `None` where it is not there or names nothing.
pub fn head_at(refs: &alt_refs::RefStore, head: &str) -> Result<Option<HeadAt>, RepoError> {
    Ok(match refs.get(head) {
        None => None,
        Some(alt_refs::RefTarget::Oid(oid)) => Some(HeadAt::Detached(*oid)),
        Some(alt_refs::RefTarget::Symbolic(target)) if stands_apart(target) => {
            match unmoved_since_held(refs, head, target)? {
                Some(alt_refs::RefTarget::Symbolic(was)) => Some(HeadAt::Branch(was)),
                Some(alt_refs::RefTarget::Oid(was)) => Some(HeadAt::Detached(was)),
                None => refs.resolve(target)?.map(HeadAt::Detached),
            }
        }
        Some(alt_refs::RefTarget::Symbolic(target)) => Some(HeadAt::Branch(target.clone())),
    })
}

/// What `head` pointed to before it was handed to the bisect scratch ref
/// `held`, where the bisect has not moved that ref since: git checks
/// nothing out until there is a commit to test, and HEAD stays put.
fn unmoved_since_held(
    refs: &alt_refs::RefStore,
    head: &str,
    held: &str,
) -> Result<Option<alt_refs::RefTarget>, RepoError> {
    if !held.starts_with("bisect/") {
        return Ok(None);
    }
    let handed = Some(alt_refs::RefTarget::Symbolic(held.to_owned()));
    for op in refs.oplog().ops()?.iter().rev() {
        let Some(tx) = alt_refs::parse_tx(&op.payload)? else {
            continue;
        };
        let moved = |c: &&alt_refs::RefChange| c.name == held && c.old.is_some();
        if tx.changes.iter().any(|c| moved(&c)) {
            return Ok(None);
        }
        let given = tx
            .changes
            .iter()
            .find(|c| c.name == head && c.new == handed);
        if let Some(given) = given {
            return Ok(given.old.clone());
        }
    }
    Ok(None)
}

impl Repository {
    /// Where the head ref `head` stands, as git reads it; `None` where it
    /// is not there or names nothing.
    pub fn head_at(&self, head: &str) -> Result<Option<HeadAt>, RepoError> {
        match &self.backend {
            Backend::Git { refs, .. } => Ok(match refs.read(head)? {
                Some(RefTarget::Symbolic(target)) => Some(HeadAt::Branch(
                    String::from_utf8_lossy(&target).into_owned(),
                )),
                Some(RefTarget::Direct(oid)) => Some(HeadAt::Detached(oid)),
                None => None,
            }),
            Backend::Alt(alt) => head_at(alt.refs()?, head),
        }
    }

    /// The short name of the branch the symbolic ref `head` names, if
    /// it names one.
    pub fn branch_of(&self, head: &str) -> Result<Option<BString>, RepoError> {
        Ok(self.symbolic_target(head)?.and_then(|name| {
            let short = name.strip_prefix(b"refs/heads/")?;
            Some(BString::from(short.to_vec()))
        }))
    }

    /// The ref the symbolic ref `name` points to, one step on; `None`
    /// where `name` is no symbolic ref. A head a rebase or a bisect holds
    /// is read as [`head_at`] has it.
    pub fn symbolic_target(&self, name: &str) -> Result<Option<BString>, RepoError> {
        Ok(match &self.backend {
            Backend::Git { refs, .. } => match refs.read(name)? {
                Some(RefTarget::Symbolic(target)) => Some(target),
                _ => None,
            },
            Backend::Alt(alt) => match alt.refs()?.get(name) {
                Some(alt_refs::RefTarget::Symbolic(target)) if stands_apart(target) => {
                    match head_at(alt.refs()?, name)? {
                        Some(HeadAt::Branch(was)) => Some(BString::from(was.into_bytes())),
                        _ => None,
                    }
                }
                Some(alt_refs::RefTarget::Symbolic(target)) => {
                    Some(BString::from(target.as_bytes().to_vec()))
                }
                _ => None,
            },
        })
    }
}
