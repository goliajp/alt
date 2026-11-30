//! The files a commit changed, each removed file that an added one was renamed
//! from beside it: found once for a commit and kept for the pages of it.
use super::changes::COMPARED;
use super::treediff::{self, Changed, Side};
use super::{READ, Reader, reader::Objects};
use alt_diff::rename;
use alt_git_codec::ObjectId;
use alt_server_store::{Error, Result};
use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// the removed files times the added ones that are searched for a file that
/// was renamed and changed
const PAIRS: usize = 40_000;
/// What such a search may come to: for each pair the bytes of its two files,
/// which the steps of comparing them are no more than. It is told by the sizes
/// the index has, before a file is opened. Past it, as past [`PAIRS`] and past
/// what an answer may read, a file is renamed only where its content is the same.
const SEARCH: u64 = 512 * 1024 * 1024;
/// What is read of files for such a search: a file is gone through byte by
/// byte to be compared, which takes a hundredth of a second for a megabyte,
/// and what is kept of it for that may be several times what it is.
const READ_FOR_IT: u64 = 4 * 1024 * 1024;
/// The commits whose files are kept, and what those hold in memory together,
/// a file counted as its paths and what else is kept of it. What a commit
/// changed is the same whenever it is asked, so nothing kept is ever wrong:
/// the one asked for longest ago is let go where there is no room. A commit
/// is kept for the repository it was read in, and found for no other.
/// Each repository reads its own objects for what it tells.
const KEPT: (usize, usize) = (64, 64 * 1024 * 1024);
/// what is kept of a file beside its paths
const FILE: usize = 128;

pub(super) struct File {
    pub(super) path: Vec<u8>,
    pub(super) previous: Option<(Vec<u8>, u32)>,
    pub(super) before: Option<Side>,
    pub(super) after: Option<Side>,
}
/// what a commit changed, as every page of it is made of
pub(super) struct Listed {
    /// the repository the commit was read in, as its store names it
    pub(super) within: String,
    pub(super) commit: ObjectId,
    pub(super) parent: Option<ObjectId>,
    pub(super) files: Vec<File>,
    pub(super) left_out: bool,
    /// every removed file was compared with every added one for a rename
    pub(super) similar: bool,
}
impl Listed {
    fn bytes(&self) -> usize {
        let file = |file: &File| {
            FILE + file.path.len() + file.previous.as_ref().map_or(0, |(path, _)| path.len())
        };
        self.files.iter().map(file).sum()
    }
}

static LISTED: Mutex<VecDeque<Arc<Listed>>> = Mutex::new(VecDeque::new());

fn kept(within: &str, commit: ObjectId) -> Option<Arc<Listed>> {
    let mut kept = LISTED.lock().expect("listed changes");
    let same = |listed: &Arc<Listed>| listed.commit == commit && listed.within == within;
    let at = kept.iter().position(same)?;
    let listed = kept.remove(at)?;
    kept.push_back(listed.clone());
    Some(listed)
}
fn keep(listed: &Arc<Listed>) {
    let mut kept = LISTED.lock().expect("listed changes");
    kept.retain(|other| (other.commit, &other.within) != (listed.commit, &listed.within));
    kept.push_back(listed.clone());
    let mut bytes: usize = kept.iter().map(|listed| listed.bytes()).sum();
    while kept.len() > KEPT.0 || bytes > KEPT.1 {
        let Some(gone) = kept.pop_front() else {
            break;
        };
        bytes -= gone.bytes();
    }
}
/// held by a test that tells what is kept, while it does
#[cfg(test)]
pub(super) static TOLD: Mutex<()> = Mutex::new(());
/// whether what that commit changed is kept for that repository
#[cfg(test)]
pub(super) fn is_kept(within: &str, commit: ObjectId) -> bool {
    let kept = LISTED.lock().expect("listed changes");
    kept.iter()
        .any(|listed| listed.commit == commit && listed.within == within)
}
/// how many commits are kept and what they hold, as it is counted
#[cfg(test)]
pub(super) fn held() -> (usize, usize) {
    let kept = LISTED.lock().expect("listed changes");
    (kept.len(), kept.iter().map(|listed| listed.bytes()).sum())
}

/// the removed files, or the added ones: where each is in `found`, and its one version
fn one_sided(found: &[Changed], removed: bool) -> Vec<(usize, Side)> {
    let version = |(at, file): (usize, &Changed)| match (file.before, file.after) {
        (Some(side), None) if removed => Some((at, side)),
        (None, Some(side)) if !removed => Some((at, side)),
        _ => None,
    };
    found.iter().enumerate().filter_map(version).collect()
}

/// Whether every removed file may be compared with every added one: by how
/// many pairs there are, and by what the index says the files of them come to.
fn searched(reader: &Reader, removed: &[(usize, Side)], added: &[(usize, Side)]) -> Result<bool> {
    if removed.len().saturating_mul(added.len()) > PAIRS {
        return Ok(false);
    }
    let bytes = |files: &[(usize, Side)]| -> Result<u64> {
        let regular = files
            .iter()
            .filter(|(_, side)| side.mode & 0o170000 == 0o100000);
        let sizes = regular.map(|(_, side)| reader.sized(side.oid).map(|sized| sized.1));
        sizes.sum()
    };
    let work = (removed.len() as u64).saturating_mul(bytes(added)?)
        + (added.len() as u64).saturating_mul(bytes(removed)?);
    Ok(work <= SEARCH)
}

/// where an added file that was renamed is in what was found, where the
/// removed one it was is, and how much of it stayed in hundredths
type Renamed = (usize, usize, u32);

/// The renames among `found`: for each added file that was renamed, where the
/// removed one it was is in `found` and how much of it stayed; and whether
/// every pair that could be one was compared.
fn renames(reader: &mut Reader, found: &[Changed]) -> Result<(Vec<Renamed>, bool)> {
    let (removed, added) = (one_sided(found, true), one_sided(found, false));
    let file = |(at, side): &(usize, Side)| -> (usize, [u8; 20], u32) {
        (
            *at,
            side.oid.as_bytes().try_into().expect("sha1 id"),
            side.mode,
        )
    };
    let ids: (Vec<_>, Vec<_>) = (
        removed.iter().map(file).collect(),
        added.iter().map(file).collect(),
    );
    let mut whole = searched(reader, &removed, &added)?;
    // A file that is not read is like no other, and is renamed only where
    // another has its very content. Once what may be read is used up no other
    // file is opened: its size is held against what is left before.
    let all = whole;
    let mut load = |from: bool, at: usize| -> Result<Vec<u8>> {
        if !all {
            return Ok(Vec::new());
        }
        let side = if from { removed[at].1 } else { added[at].1 };
        match reader.within(side.oid, COMPARED) {
            Ok(Some((_, bytes))) => Ok(bytes),
            Ok(None) | Err(Error::Limit(READ)) => {
                whole = false;
                Ok(Vec::new())
            }
            Err(error) => Err(error),
        }
    };
    let sources = named(found, &ids.0);
    let targets = named(found, &ids.1);
    let paired = rename::detect(&sources, &targets, &mut load)?;
    let renames = paired
        .iter()
        .map(|pair| (ids.1[pair.dst].0, ids.0[pair.src].0, pair.percent()));
    Ok((renames.collect(), whole))
}
fn named<'a>(found: &'a [Changed], ids: &'a [(usize, [u8; 20], u32)]) -> Vec<rename::File<'a>> {
    let file = |(at, id, mode): &'a (usize, [u8; 20], u32)| rename::File {
        path: &found[*at].path,
        id,
        mode: *mode,
    };
    ids.iter().map(file).collect()
}

/// `found` with each removed file that an added one was renamed from put
/// beside it, and whether every pair that could be one was compared.
fn paired(reader: &mut Reader, found: Vec<Changed>) -> Result<(Vec<File>, bool)> {
    let (renames, whole) = renames(reader, &found)?;
    let mut from = vec![None; found.len()];
    let mut gone = vec![false; found.len()];
    for (added, removed, percent) in renames {
        from[added] = Some((removed, percent));
        gone[removed] = true;
    }
    let mut files = Vec::new();
    for (at, changed) in found.iter().enumerate() {
        if gone[at] {
            continue;
        }
        let previous = from[at].map(|(source, percent)| (&found[source], percent));
        files.push(File {
            path: changed.path.clone(),
            previous: previous.map(|(source, percent)| (source.path.clone(), percent)),
            before: previous.map_or(changed.before, |(source, _)| source.before),
            after: changed.after,
        });
    }
    Ok((files, whole))
}

/// What the commit `asked`, or the one a tag of that id leads to, changed from
/// its first parent, or from nothing where it has none: as it is kept, or
/// found now and kept for the pages after this one.
pub(super) fn listed(
    (objects, within): (&dyn Objects, &str),
    (asked, gone): (ObjectId, Option<&AtomicBool>),
) -> Result<Arc<Listed>> {
    let mut reader = Reader::new(objects, gone);
    let (oid, commit) = reader.commit(asked)?;
    if let Some(listed) = kept(within, oid) {
        return Ok(listed);
    }
    let tree =
        |commit: &alt_git_codec::Commit| commit.tree().ok_or(Error::Integrity("commit tree"));
    let parent = commit.parents().next();
    let below = match parent {
        Some(parent) => Some(tree(&reader.commit(parent)?.1)?),
        None => None,
    };
    // the trees from the root down to where the walk is are held at once
    let mut walk = Reader::new(objects, gone).within_bytes(treediff::TREES);
    let found = treediff::between(&mut walk, below, Some(tree(&commit)?))?;
    let mut reader = Reader::new(objects, gone).within_bytes(READ_FOR_IT);
    let (files, similar) = paired(&mut reader, found.files)?;
    let listed = Arc::new(Listed {
        within: within.to_owned(),
        commit: oid,
        parent,
        files,
        left_out: found.left_out,
        similar,
    });
    keep(&listed);
    Ok(listed)
}
