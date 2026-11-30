//! The trees an answer reads again and again as it goes down a history, kept
//! by their ids while it is made.
use super::Reader;
use alt_git_codec::{ObjectId, Tree, TreeEntry};
use alt_server_store::Result;
use std::collections::HashMap;
use std::rc::Rc;

/// The trees kept at once, and what they hold in memory, an entry counted as
/// its name and what else is kept of it. Past either all are let go and read
/// again as they are asked for.
const KEPT: (usize, usize) = (4096, 32 * 1024 * 1024);
/// what is kept of an entry of a tree beside its name
const ENTRY: usize = 64;
/// the entries of a tree out of order that are gone through in one step of work
const SCANNED: usize = 1024;
/// the mode of a directory, which the tree of a commit is
pub(super) const DIRECTORY: u32 = 0o040000;

/// A tree and whether its entries are in the order Git writes them, by which
/// one of them is found without going through the others.
struct Kept {
    tree: Rc<Tree>,
    ordered: bool,
}
#[derive(Default)]
pub(super) struct Trees {
    kept: HashMap<ObjectId, Kept>,
    bytes: usize,
}

/// the name an entry is ordered by: that of a directory as if it ended in `/`
fn ordered_by(name: &[u8], directory: bool) -> impl Iterator<Item = u8> + '_ {
    name.iter().copied().chain(directory.then_some(b'/'))
}
fn key(entry: &TreeEntry) -> impl Iterator<Item = u8> + '_ {
    ordered_by(&entry.name, entry.mode.is_tree())
}
/// the entry of that name in a tree whose entries are in order
fn found<'t>(tree: &'t Tree, name: &[u8]) -> Option<&'t TreeEntry> {
    [false, true].into_iter().find_map(|directory| {
        let wanted = |entry: &TreeEntry| key(entry).cmp(ordered_by(name, directory));
        let at = tree.entries.binary_search_by(wanted).ok()?;
        Some(&tree.entries[at])
    })
}

impl Trees {
    fn kept(&mut self, reader: &mut Reader, oid: ObjectId) -> Result<&Kept> {
        if !self.kept.contains_key(&oid) {
            let tree = reader.tree(oid)?;
            let bytes: usize = (tree.entries.iter().map(|e| e.name.len() + ENTRY)).sum();
            if self.kept.len() >= KEPT.0 || self.bytes + bytes > KEPT.1 {
                self.kept.clear();
                self.bytes = 0;
            }
            self.bytes += bytes;
            let ordered = tree.entries.is_sorted_by(|a, b| key(a).lt(key(b)));
            let tree = Rc::new(tree);
            self.kept.insert(oid, Kept { tree, ordered });
        }
        Ok(&self.kept[&oid])
    }
    pub(super) fn tree(&mut self, reader: &mut Reader, oid: ObjectId) -> Result<Rc<Tree>> {
        Ok(self.kept(reader, oid)?.tree.clone())
    }
    /// what the trees kept hold in memory, as it is counted
    #[cfg(test)]
    pub(super) fn held(&self) -> (usize, usize) {
        (self.kept.len(), self.bytes)
    }
    /// The id and the mode of what is at `path` under the tree `root`, the
    /// root itself where the path is empty; none where nothing is there. Each
    /// tree looked into is a step of work, and one whose entries are out of
    /// order as many as going through it takes.
    pub(super) fn at(
        &mut self,
        reader: &mut Reader,
        root: ObjectId,
        path: &[u8],
    ) -> Result<Option<(ObjectId, u32)>> {
        let mut at = (root, DIRECTORY);
        if path.is_empty() {
            return Ok(Some(at));
        }
        for component in path.split(|b| *b == b'/') {
            if at.1 & 0o170000 != DIRECTORY {
                return Ok(None);
            }
            let kept = self.kept(reader, at.0)?;
            let (tree, ordered) = (kept.tree.clone(), kept.ordered);
            reader.spend(if ordered {
                1
            } else {
                1 + (tree.entries.len() / SCANNED) as u64
            })?;
            let entry = match ordered {
                true => found(&tree, component),
                false => (tree.entries.iter()).find(|e| e.name.as_slice() == component),
            };
            let Some(entry) = entry else {
                return Ok(None);
            };
            at = (entry.oid, entry.mode.value());
        }
        Ok(Some(at))
    }
}
