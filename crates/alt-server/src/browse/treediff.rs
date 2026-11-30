//! The files that differ between two trees.
use super::{READ, Reader};
use alt_git_codec::{ObjectId, Tree, TreeEntry};
use alt_server_store::{Error, Result};

/// the files found; a commit that changed more is told so
pub(super) const MOST: usize = 50_000;
/// The longest path of a file that is found, which is the longest a request
/// asks for a file by: a longer one, and what is under a directory of a longer
/// one, is left out. No path being longer, none is deeper than half of it.
pub(super) const PATH: usize = 4096;
/// what the paths of the files found come to together
pub(super) const PATHS: usize = 8 * 1024 * 1024;
/// the trees read to find them, which are what the walk holds at the most
pub(super) const TREES: u64 = 16 * 1024 * 1024;

/// one version of a file: its id and the mode its directory has it with
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Side {
    pub(super) oid: ObjectId,
    pub(super) mode: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Changed {
    pub(super) path: Vec<u8>,
    pub(super) before: Option<Side>,
    pub(super) after: Option<Side>,
}
/// the files found to differ, and whether some were left out
#[derive(Debug, Default)]
pub(super) struct Found {
    pub(super) files: Vec<Changed>,
    pub(super) left_out: bool,
    /// what the paths of `files` come to
    bytes: usize,
    /// nothing more is looked for
    ended: bool,
}

/// A directory as either tree has it, and how far each was gone through. Its
/// path is the first `prefix` bytes of the path the walk is at.
struct Under {
    prefix: usize,
    old: Tree,
    new: Tree,
    at: (usize, usize),
}
impl Under {
    fn of(prefix: usize, old: Tree, new: Tree) -> Self {
        let at = (0, 0);
        Under {
            prefix,
            old,
            new,
            at,
        }
    }
    /// the next name of the two trees, as the one, the other or both have it
    fn next(&mut self) -> Option<(Option<&TreeEntry>, Option<&TreeEntry>)> {
        let (old, new) = (
            self.old.entries.get(self.at.0),
            self.new.entries.get(self.at.1),
        );
        let order = match (old, new) {
            (None, None) => return None,
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(old), Some(new)) => old.tree_order(new),
        };
        self.at.0 += usize::from(order.is_le());
        self.at.1 += usize::from(order.is_ge());
        Some((old.filter(|_| order.is_le()), new.filter(|_| order.is_ge())))
    }
}

fn directory(entry: &TreeEntry) -> Option<ObjectId> {
    entry.mode.is_tree().then_some(entry.oid)
}
fn file(entry: &TreeEntry) -> Option<Side> {
    (!entry.mode.is_tree()).then(|| Side {
        oid: entry.oid,
        mode: entry.mode.value(),
    })
}
fn read(reader: &mut Reader, oid: Option<ObjectId>) -> Result<Tree> {
    match oid {
        Some(oid) => reader.tree(oid),
        None => Ok(Tree { entries: vec![] }),
    }
}

/// The two trees of a directory that differs, read; none where neither side
/// is a directory. Where what an answer may read of the trees is used up the
/// walk is ended with the files found so far, which may be none, and is told
/// to have left some out.
fn below_read(
    reader: &mut Reader,
    found: &mut Found,
    below: (Option<ObjectId>, Option<ObjectId>),
) -> Result<Option<(Tree, Tree)>> {
    if below == (None, None) {
        return Ok(None);
    }
    match (read(reader, below.0), read(reader, below.1)) {
        (Ok(old), Ok(new)) => Ok(Some((old, new))),
        (Err(Error::Limit(READ)), _) | (_, Err(Error::Limit(READ))) => {
            (found.left_out, found.ended) = (true, true);
            Ok(None)
        }
        (Err(error), _) | (_, Err(error)) => Err(error),
    }
}

impl Found {
    /// what the paths of the files found come to
    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }
    /// Puts down the file at `path`; whether there was room for it.
    fn file(&mut self, path: &[u8], before: Option<Side>, after: Option<Side>) -> bool {
        if self.files.len() == MOST || self.bytes + path.len() > PATHS {
            (self.left_out, self.ended) = (true, true);
            return false;
        }
        self.bytes += path.len();
        self.files.push(Changed {
            path: path.to_vec(),
            before,
            after,
        });
        true
    }
}

/// The files that are not the same under the tree `old` and under the tree
/// `new`, a tree that is not there counted as an empty one, in the order the
/// trees have them directory by directory. A directory that became a file, or
/// a file a directory, is the files of the one removed and those of the other
/// added. What is found is bounded whatever the trees hold: no more files
/// than [`MOST`], none of a path longer than [`PATH`], no more of paths than
/// [`PATHS`], and no more of trees than an answer may read. Whether something
/// was left out for one of these is told beside the files. One path is held
/// while the trees are gone through, and the trees from the root to where
/// the walk is.
pub(super) fn between(
    reader: &mut Reader,
    old: Option<ObjectId>,
    new: Option<ObjectId>,
) -> Result<Found> {
    let mut found = Found::default();
    let mut path = Vec::new();
    // the two trees themselves may be more than is read: then nothing is found
    let Some(root) = below_read(reader, &mut found, (old, new))? else {
        return Ok(found);
    };
    let mut walk = vec![Under::of(0, root.0, root.1)];
    while let Some(under) = walk.last_mut().filter(|_| !found.ended) {
        reader.spend(0)?;
        path.truncate(under.prefix);
        let Some((old, new)) = under.next() else {
            walk.pop();
            continue;
        };
        if let (Some(old), Some(new)) = (old, new)
            && (old.oid, old.mode.value()) == (new.oid, new.mode.value())
        {
            continue;
        }
        let name = old.or(new).expect("one of the two").name.as_slice();
        if !path.is_empty() {
            path.push(b'/');
        }
        path.extend_from_slice(name);
        if path.len() > PATH {
            found.left_out = true;
            continue;
        }
        let (before, after) = (old.and_then(file), new.and_then(file));
        if before.is_some() || after.is_some() {
            found.file(&path, before, after);
        }
        let below = (old.and_then(directory), new.and_then(directory));
        let Some((old, new)) = below_read(reader, &mut found, below)? else {
            continue;
        };
        walk.push(Under::of(path.len(), old, new));
    }
    Ok(found)
}
