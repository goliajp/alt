//! The trees an answer reads again and again as it goes down a history, kept
//! by their ids while it is made.
use super::Reader;
use alt_git_codec::{ObjectId, Tree};
use alt_server_store::Result;
use std::collections::HashMap;
use std::rc::Rc;

/// the trees kept at once; past it all are let go and read again as they are asked
const KEPT: usize = 4096;
/// the mode of a directory, which the tree of a commit is
pub(super) const DIRECTORY: u32 = 0o040000;

#[derive(Default)]
pub(super) struct Trees {
    kept: HashMap<ObjectId, Rc<Tree>>,
}
impl Trees {
    pub(super) fn tree(&mut self, reader: &mut Reader, oid: ObjectId) -> Result<Rc<Tree>> {
        if let Some(tree) = self.kept.get(&oid) {
            return Ok(tree.clone());
        }
        let tree = Rc::new(reader.tree(oid)?);
        if self.kept.len() >= KEPT {
            self.kept.clear();
        }
        self.kept.insert(oid, tree.clone());
        Ok(tree)
    }
    /// The id and the mode of what is at `path` under the tree `root`, the
    /// root itself where the path is empty; none where nothing is there.
    pub(super) fn at(
        &mut self,
        reader: &mut Reader,
        root: ObjectId,
        path: &[u8],
    ) -> Result<Option<(ObjectId, u32)>> {
        let mut found = (root, DIRECTORY);
        if path.is_empty() {
            return Ok(Some(found));
        }
        for component in path.split(|b| *b == b'/') {
            if found.1 & 0o170000 != DIRECTORY {
                return Ok(None);
            }
            let tree = self.tree(reader, found.0)?;
            let entry = (tree.entries.iter()).find(|e| e.name.as_slice() == component);
            let Some(entry) = entry else {
                return Ok(None);
            };
            found = (entry.oid, entry.mode.value());
        }
        Ok(Some(found))
    }
}
