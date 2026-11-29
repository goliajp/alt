//! The files that differ between two trees.
use super::{READ, Reader};
use alt_git_codec::{ObjectId, Tree, TreeEntry};
use alt_server_store::{Error, Result};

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
enum Work {
    Found(Changed),
    /// a directory of that path, as either tree has it
    Under(Vec<u8>, Option<ObjectId>, Option<ObjectId>),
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

/// The files that are not the same under the tree `old` and under the tree
/// `new`, a tree that is not there counted as an empty one, in the order the
/// trees have them directory by directory. No more than `most` are found: whether
/// there are more is told beside them, as it is where what an answer may read
/// of the trees ran out after some were found. A directory that became a file,
/// or a file a directory, is the files of the one removed and those of the
/// other added.
pub(super) fn between(
    reader: &mut Reader,
    old: Option<ObjectId>,
    new: Option<ObjectId>,
    most: usize,
) -> Result<(Vec<Changed>, bool)> {
    let mut found = Vec::new();
    let mut work = vec![Work::Under(Vec::new(), old, new)];
    while let Some(next) = work.pop() {
        let (prefix, old, new) = match next {
            Work::Found(_) if found.len() == most => return Ok((found, true)),
            Work::Found(changed) => {
                found.push(changed);
                continue;
            }
            Work::Under(prefix, old, new) => (prefix, old, new),
        };
        let mut read = |oid: Option<ObjectId>| match oid {
            Some(oid) => reader.tree(oid),
            None => Ok(Tree { entries: vec![] }),
        };
        let (old, new) = match (read(old), read(new)) {
            (Ok(old), Ok(new)) => (old, new),
            (Err(Error::Limit(READ)), _) | (_, Err(Error::Limit(READ))) if !found.is_empty() => {
                return Ok((found, true));
            }
            (Err(error), _) | (_, Err(error)) => return Err(error),
        };
        // what is under this directory is worked through before what was left
        // to do after it: the last put on is the first taken off
        let before = work.len();
        let (mut olds, mut news) = (old.entries.iter().peekable(), new.entries.iter().peekable());
        loop {
            let order = match (olds.peek(), news.peek()) {
                (None, None) => break,
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(old), Some(new)) => old.tree_order(new),
            };
            let old = order.is_le().then(|| olds.next()).flatten();
            let new = order.is_ge().then(|| news.next()).flatten();
            if let (Some(old), Some(new)) = (old, new)
                && (old.oid, old.mode.value()) == (new.oid, new.mode.value())
            {
                continue;
            }
            let name = old.or(new).expect("one of the two").name.as_slice();
            let between: &[u8] = if prefix.is_empty() { b"" } else { b"/" };
            let path = [&prefix, between, name].concat();
            let (before, after) = (old.and_then(file), new.and_then(file));
            let under = (old.and_then(directory), new.and_then(directory));
            if before.is_some() || after.is_some() {
                work.push(Work::Found(Changed {
                    path: path.clone(),
                    before,
                    after,
                }));
            }
            if under != (None, None) {
                work.push(Work::Under(path, under.0, under.1));
            }
        }
        work[before..].reverse();
    }
    Ok((found, false))
}
