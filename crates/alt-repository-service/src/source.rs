use crate::Result;
use alt_git_codec::{ObjectId, ObjectKind};
use std::io::Read;

/// The adapter must expose only this repository's pinned objects and this
/// request's staged objects. Missing and unauthorized objects are indistinguishable.
/// Readers must enforce timeouts/cancellation; graph limits bound bytes and work.
pub trait ObjectSource {
    fn open(&self, oid: ObjectId) -> Result<Option<ObjectReader<'_>>>;
    /// The kind of an object the repository already holds verified, together with
    /// everything it references. Such an object is not read again.
    fn settled(&self, _oid: ObjectId) -> Result<Option<ObjectKind>> {
        Ok(None)
    }
    /// Whether the repository the source is read from took in before all the
    /// source has, as what an export reads of an instance was: of what `git
    /// fsck` refuses, the lines that say who signed its commits and tags are
    /// then not refused again. Whoever imports the export holds them to it.
    fn signed_before(&self) -> bool {
        false
    }
}
pub struct ObjectReader<'a> {
    pub kind: ObjectKind,
    pub bytes: u64,
    pub reader: Box<dyn Read + 'a>,
}
