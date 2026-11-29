//! The objects of the live segments a push is now refused for, as an operator
//! is told of them before an instance is upgraded.

use super::{NO_REPOSITORY, Reading};
use crate::{Error, Result, Store, store::instance_unlocked};
use alt_pack_segment::SegmentSet;

impl Store {
    /// The trees, commits and tags of the live segments of `repository` that a
    /// push is now refused for: each with its segment, its id, its kind and
    /// why, in the words of `git fsck`. Nothing is changed, and nothing is
    /// read that schema 21 does not have: it is asked before an instance is
    /// upgraded.
    pub fn refused_objects(
        &mut self,
        repository: &str,
        told: Reading<'_>,
    ) -> Result<Vec<RefusedObject>> {
        let mut tx = self.client.transaction()?;
        instance_unlocked(&mut tx, &self.spec, &self.signing_key)?;
        let known = tx.query_opt("SELECT 1 FROM alt_repositories WHERE id=$1", &[&repository])?;
        if known.is_none() {
            return Err(Error::Precondition(NO_REPOSITORY));
        }
        let ids = Self::live_segment_ids(&mut tx, repository)?;
        tx.commit()?;
        let set = self.segments_as_they_are(repository, &ids)?;
        let (mut read, all, mut refused) = (0, set.objects(), Vec::new());
        let mut each = || {
            read += 1;
            told(repository, read, all)
        };
        for (at, (part, segment)) in ids.iter().zip(set.segments()).enumerate() {
            let before = SegmentSet::new(set.segments()[..at].to_vec());
            let found = alt_pack_segment::refused_objects(segment, &before, &mut each);
            for (object, kind, why) in found.map_err(|_| Error::Integrity("pack segment index"))? {
                let kind = match kind {
                    alt_pack_segment::Kind::Tree => "tree",
                    alt_pack_segment::Kind::Commit => "commit",
                    alt_pack_segment::Kind::Tag => "tag",
                    alt_pack_segment::Kind::Blob => "blob",
                };
                let (segment, object) = (part.0.clone(), alt_pack_segment::hex(&object));
                refused.push(RefusedObject {
                    segment,
                    object,
                    kind,
                    why,
                });
            }
        }
        Ok(refused)
    }
}

/// An object a push is now refused for, as [`Store::refused_objects`] tells of it.
pub struct RefusedObject {
    pub segment: String,
    pub object: String,
    /// `tree`, `commit` or `tag`
    pub kind: &'static str,
    /// in the words of `git fsck`
    pub why: &'static str,
}
