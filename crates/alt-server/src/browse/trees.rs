//! The trees an answer reads again and again as it goes down a history, kept
//! by their ids while it is made.
use super::Reader;
use alt_git_codec::{ObjectId, Tree, TreeEntry};
use alt_server_store::Result;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

/// The trees kept at once, and what they hold in memory, an entry counted as
/// its name and what else is kept of it. Past either all are let go and read
/// again as they are asked for.
pub(super) const KEPT: (usize, usize) = (4096, 32 * 1024 * 1024);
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
    /// of a tree out of order: whether its entries were gone through for some
    /// already, after which it is sorted to be looked into again
    scanned: bool,
    /// of a tree out of order: the places of its entries sorted by all an
    /// entry is, made the second time entries are looked for among them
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
/// the order of entries by all they are: two of one name, which a tree out of
/// order may have, are apart in it
fn whole(a: &TreeEntry, b: &TreeEntry) -> Ordering {
    let rest = |entry: &TreeEntry| (entry.oid, entry.mode.value());
    key(a).cmp(key(b)).then_with(|| rest(a).cmp(&rest(b)))
}
/// the entry of that name in a tree whose entries are in order
fn found<'t>(tree: &'t Tree, name: &[u8]) -> Option<&'t TreeEntry> {
    [false, true].into_iter().find_map(|directory| {
        let wanted = |entry: &TreeEntry| key(entry).cmp(ordered_by(name, directory));
        let at = tree.entries.binary_search_by(wanted).ok()?;
        Some(&tree.entries[at])
    })
}

/// The work of looking for entries as it is done: counted against what an
/// answer may do each time it comes to a step, not once all is done.
struct Compared<'a, 'r> {
    reader: &'a mut Reader<'r>,
    pending: u64,
}
impl Compared<'_, '_> {
    fn one(&mut self) {
        self.pending += 1;
        counted(1);
    }
    /// counts the steps that what was compared so far comes to
    fn settle(&mut self) -> Result<()> {
        let steps = self.pending / COMPARED;
        self.pending %= COMPARED;
        match steps {
            0 => Ok(()),
            steps => self.reader.spend(steps),
        }
    }
}

/// all an entry is: its name, and its id and mode
type Whole<'a> = (&'a [u8], (ObjectId, u32));
/// what is at a path, and the trees looked into on the way with their bytes
type Weighed = (Option<(ObjectId, u32)>, Vec<(ObjectId, u64)>);

/// Which of `wanted` a tree has, found by going through its entries once:
/// each is looked up among those wanted by all it is.
fn gone_through(tree: &Tree, wanted: &[&TreeEntry]) -> Vec<bool> {
    let all = |entry: &'_ TreeEntry| (entry.oid, entry.mode.value());
    let mut sought: HashMap<Whole, Vec<usize>> = HashMap::new();
    for (index, entry) in wanted.iter().enumerate() {
        let same = sought.entry((&entry.name, all(entry))).or_default();
        same.push(index);
    }
    let mut has = vec![false; wanted.len()];
    for entry in &tree.entries {
        if sought.is_empty() {
            break;
        }
        for index in (sought.remove(&(&entry.name[..], all(entry)))).unwrap_or_default() {
            has[index] = true;
        }
    }
    has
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
            let (scanned, sorted) = (false, None);
            self.kept.insert(
                oid,
                Kept {
                    tree,
                    ordered,
                    scanned,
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
    /// The places of the entries of a tree out of order, sorted by all an
    /// entry is: made once, which is counted as the sorting it takes.
    fn sorted(&mut self, reader: &mut Reader, oid: ObjectId) -> Result<Rc<Vec<u32>>> {
        let kept = self.kept(reader, oid)?;
        if let Some(sorted) = &kept.sorted {
            return Ok(sorted.clone());
        }
        let tree = kept.tree.clone();
        let entries = tree.entries.len() as u64;
        reader.spend(entries * u64::from(entries.max(2).ilog2() + 1) / COMPARED)?;
        let mut places: Vec<u32> = (0..entries as u32).collect();
        places.sort_by(|a, b| whole(&tree.entries[*a as usize], &tree.entries[*b as usize]));
        self.bytes += places.len() * 4;
        let places = Rc::new(places);
        // the places are held as the trees are: past what is kept, all is let go
        if self.bytes > KEPT.1 {
            self.kept.clear();
            self.bytes = 0;
        } else if let Some(kept) = self.kept.get_mut(&oid) {
            kept.sorted = Some(places.clone());
        }
        Ok(places)
    }
    /// Which of `wanted` the tree `oid` has, an entry for an entry, whatever
    /// order the tree has them in and `wanted` is in. In a tree in order each
    /// is looked for by its name. A tree out of order is gone through once
    /// the first time, which takes no sorting; looked into again, it is
    /// sorted by all an entry is and each is looked for in that. The entries
    /// held against one another are counted as work as they are.
    pub(super) fn has(
        &mut self,
        reader: &mut Reader,
        oid: ObjectId,
        wanted: &[&TreeEntry],
    ) -> Result<Vec<bool>> {
        let kept = self.kept(reader, oid)?;
        let (tree, ordered, scanned) = (kept.tree.clone(), kept.ordered, kept.scanned);
        reader.spend(1)?;
        if !ordered && !scanned {
            reader.spend((tree.entries.len() / SCANNED) as u64)?;
            if let Some(kept) = self.kept.get_mut(&oid) {
                kept.scanned = true;
            }
            return Ok(gone_through(&tree, wanted));
        }
        let places = match ordered {
            true => None,
            false => Some(self.sorted(reader, oid)?),
        };
        let at = |place: usize| match &places {
            Some(places) => &tree.entries[places[place] as usize],
            None => &tree.entries[place],
        };
        let mut compared = Compared { reader, pending: 0 };
        let mut has = Vec::with_capacity(wanted.len());
        for entry in wanted {
            let (mut low, mut high) = (0, tree.entries.len());
            while low < high {
                let middle = low + (high - low) / 2;
                compared.one();
                // a tree in order has one entry of a name at the most
                let before = match ordered {
                    true => key(at(middle)).cmp(key(entry)),
                    false => whole(at(middle), entry),
                };
                match before.is_lt() {
                    true => low = middle + 1,
                    false => high = middle,
                }
            }
            has.push(low < tree.entries.len() && at(low) == *entry);
            compared.settle()?;
        }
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
        Ok(self.weighed(reader, root, path)?.0)
    }
    /// [`Trees::at`], with the trees looked into on the way and their bytes
    pub(super) fn weighed(
        &mut self,
        reader: &mut Reader,
        root: ObjectId,
        path: &[u8],
    ) -> Result<Weighed> {
        let (mut at, mut looked) = ((root, DIRECTORY), Vec::new());
        if path.is_empty() {
            return Ok((Some(at), looked));
        }
        for component in path.split(|b| *b == b'/') {
            if at.1 & 0o170000 != DIRECTORY {
                return Ok((None, looked));
            }
            let kept = self.kept(reader, at.0)?;
            let (tree, ordered) = (kept.tree.clone(), kept.ordered);
            looked.push((at.0, reader.sized(at.0)?.1));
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
                return Ok((None, looked));
            };
            at = (entry.oid, entry.mode.value());
        }
        Ok((Some(at), looked))
    }
}
