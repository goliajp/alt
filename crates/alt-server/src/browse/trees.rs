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
/// the entries held against one another in one step of work
const COMPARED: u64 = 1024;
/// the mode of a directory, which the tree of a commit is
pub(super) const DIRECTORY: u32 = 0o040000;

/// A tree and whether its entries are in the order Git writes them, by which
/// one of them is found without going through the others.
struct Kept {
    tree: Rc<Tree>,
    ordered: bool,
    /// of a tree out of order: the places of its entries in the order Git
    /// writes them, made once an entry is looked for among them
    sorted: Option<Rc<Vec<u32>>>,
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

#[cfg(test)]
thread_local! {
    /// the entries held against one another by this thread
    pub(super) static COMPARISONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
fn counted(_compared: u64) {
    #[cfg(test)]
    COMPARISONS.with(|all| all.set(all.get() + _compared));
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
            let sorted = None;
            self.kept.insert(
                oid,
                Kept {
                    tree,
                    ordered,
                    sorted,
                },
            );
        }
        Ok(&self.kept[&oid])
    }
    #[cfg(test)]
    pub(super) fn tree(&mut self, reader: &mut Reader, oid: ObjectId) -> Result<Rc<Tree>> {
        Ok(self.kept(reader, oid)?.tree.clone())
    }
    /// The places of the entries of a tree in the order Git writes them: those
    /// they are at in a tree in order, and of one out of order those it would
    /// have them at, which takes sorting it once and is counted as that.
    fn places(&mut self, reader: &mut Reader, oid: ObjectId) -> Result<Option<Rc<Vec<u32>>>> {
        let kept = self.kept(reader, oid)?;
        if kept.ordered || kept.sorted.is_some() {
            return Ok(kept.sorted.clone());
        }
        let tree = kept.tree.clone();
        let entries = tree.entries.len() as u64;
        reader.spend(entries * u64::from(entries.max(2).ilog2() + 1) / COMPARED)?;
        let mut places: Vec<u32> = (0..entries as u32).collect();
        places.sort_by(|a, b| key(&tree.entries[*a as usize]).cmp(key(&tree.entries[*b as usize])));
        self.bytes += places.len() * 4;
        let places = Rc::new(places);
        if let Some(kept) = self.kept.get_mut(&oid) {
            kept.sorted = Some(places.clone());
        }
        Ok(Some(places))
    }
    /// Which of `wanted` the tree `oid` has, an entry for an entry: each is
    /// looked for by its name among the entries in order, whatever order the
    /// tree has them in and `wanted` is in. The entries held against one
    /// another are counted as work.
    pub(super) fn has(
        &mut self,
        reader: &mut Reader,
        oid: ObjectId,
        wanted: &[&TreeEntry],
    ) -> Result<Vec<bool>> {
        let places = self.places(reader, oid)?;
        let tree = self.kept(reader, oid)?.tree.clone();
        let at = |place: usize| match &places {
            Some(places) => &tree.entries[places[place] as usize],
            None => &tree.entries[place],
        };
        let mut compared = 0u64;
        let mut has = Vec::with_capacity(wanted.len());
        for entry in wanted {
            let (mut low, mut high) = (0, tree.entries.len());
            while low < high {
                let middle = low + (high - low) / 2;
                compared += 1;
                match key(at(middle)).cmp(key(entry)).is_lt() {
                    true => low = middle + 1,
                    false => high = middle,
                }
            }
            // entries of one name follow one another, in a tree that has such
            let mut found = false;
            while !found && low < tree.entries.len() && key(at(low)).eq(key(entry)) {
                (found, low, compared) = (at(low) == *entry, low + 1, compared + 1);
            }
            has.push(found);
        }
        counted(compared);
        reader.spend(1 + compared / COMPARED)?;
        Ok(has)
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
