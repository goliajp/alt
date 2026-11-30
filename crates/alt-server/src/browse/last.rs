//! The commit that last changed each entry of a directory.
//!
//! An entry was last changed by the nearest commit below the one asked about
//! that has it otherwise than each of its parents has, or that has no parent.
//! From a commit that has it as one of its parents does, the search goes on
//! to the first such parent, as `git log -- <path>` follows a history. The
//! entries of a directory are searched for together: the commits are gone
//! through from the latest down, each once, with the entries still sought at it.
use super::last_cursor::{CURSOR, Frontier, read, written};
use super::last_owed::Owed;
pub(super) use super::last_told::LastPage;
use super::last_told::told;
#[cfg(test)]
pub(super) use super::last_told::{Last, SUMMARY, Told};
use super::listing::pathed;
use super::reader::{self, Objects, Stored};
use super::trees::{DIRECTORY, Trees};
use super::{READ, Reader, display, path_bytes, reached};
use crate::git_packs::{id, raw};
use alt_git_codec::{ObjectId, Tree};
use alt_pack_segment::Oid;
use alt_server_store::{Credential, Error, Result, Store};
use std::sync::atomic::AtomicBool;

/// the entries of a directory one answer searches for
const WINDOW: usize = 200;
/// The work one answer does: about what two thousand commits of a history
/// without merges take, a commit and its parent a step each and the trees
/// looked into and gone through as many as that takes. An entry not found by
/// then is asked for again with what the answer says to go on from.
pub(super) const STEPS: u64 = 8000;
/// The work of holding what a request says to go on from to what an answer
/// could have said, which is not taken of the work of the search, nor what is
/// read for it of what the search may read: more than any an answer gives
/// takes, two hundred commits each looked for down a path of two thousand
/// directories.
const CHECKED: u64 = 1_000_000;
struct Search<'a, 'r> {
    reader: &'a mut Reader<'r>,
    trees: Trees,
    path: &'a [u8],
    /// the directory as the commit asked about has it
    target: &'a Tree,
    frontier: Frontier,
    found: Vec<(usize, Oid)>,
    owed: Owed,
}
impl Search<'_, '_> {
    /// the directory of `commit`, whose tree is `root`, where the path is one
    /// there; the trees down to it are weighed for what going on from the
    /// commit reads
    fn directory(&mut self, commit: Oid, root: &Oid) -> Result<Option<ObjectId>> {
        let (at, mut looked) = (self.trees).weighed(self.reader, id(root), self.path)?;
        let directory = at.and_then(|(oid, mode)| (mode & 0o170000 == DIRECTORY).then_some(oid));
        if let Some(directory) = directory {
            looked.push((directory, self.reader.sized(directory)?.1));
        }
        self.owed.weigh(commit, looked.into());
        Ok(directory)
    }
    fn seek(&mut self, commit: Oid, mut sought: Vec<usize>) -> Result<()> {
        let generation = self.reader.known(&commit)?.generation;
        let at = self.frontier.entry((generation, commit)).or_default();
        at.append(&mut sought);
        at.sort_unstable();
        self.owed.count(commit);
        Ok(())
    }
    /// Which of `sought` the directory `there` has as the one asked about has
    /// them, and which it has otherwise or not at all.
    fn held(&mut self, there: ObjectId, sought: Vec<usize>) -> Result<(Vec<usize>, Vec<usize>)> {
        let wanted: Vec<_> = (sought.iter())
            .map(|index| &self.target.entries[*index])
            .collect();
        let has = self.trees.has(self.reader, there, &wanted)?;
        let (mut same, mut other) = (Vec::new(), Vec::new());
        for (index, has) in sought.into_iter().zip(has) {
            match has {
                true => same.push(index),
                false => other.push(index),
            }
        }
        Ok((same, other))
    }
    /// Goes through a commit of the frontier: each entry sought at it is
    /// found to be changed by it, or sought at one of its parents. Nothing
    /// is put down before all of the step was read and counted, and nothing
    /// where going on from the commits the search would then be at reads
    /// more than a request may read for that: whether it was put down.
    fn step(&mut self, (generation, commit): (u32, Oid)) -> Result<bool> {
        self.reader.spend(1)?;
        let info = self.reader.known(&commit)?;
        let here = self.directory(commit, &info.tree)?;
        let mut sought = self.frontier[&(generation, commit)].clone();
        let mut moved = Vec::new();
        for parent in &info.parents {
            if sought.is_empty() {
                break;
            }
            self.reader.spend(1)?;
            let below = self.reader.known(parent)?;
            let there = match below.tree == info.tree {
                true => {
                    self.owed.weigh(*parent, self.owed.path(&commit));
                    here
                }
                false => self.directory(*parent, &below.tree)?,
            };
            let Some(there) = there else {
                continue;
            };
            let (same, other) = match Some(there) == here {
                true => (std::mem::take(&mut sought), Vec::new()),
                false => self.held(there, std::mem::take(&mut sought))?,
            };
            sought = other;
            if !same.is_empty() {
                moved.push((*parent, same));
            }
        }
        let reached: Vec<Oid> = moved.iter().map(|(parent, _)| *parent).collect();
        if !(self.owed).moved(sought.is_empty().then_some(&commit), &reached) {
            return Ok(false);
        }
        self.frontier.remove(&(generation, commit));
        self.found
            .extend(sought.into_iter().map(|index| (index, commit)));
        for (parent, sought) in moved {
            self.seek(parent, sought)?;
        }
        Ok(true)
    }
    /// Steps until every entry is found, or the work of an answer is done, or
    /// going on from where the search would be takes more reading than a
    /// request has for it: the next answer goes on from where this one is
    /// then. The commits are gone through from the latest down; where the
    /// step at one cannot be put down, the next commit down is tried, so
    /// that the answer gets somewhere. An answer that cannot take one step
    /// within its work is refused with that.
    fn run(&mut self) -> Result<()> {
        let mut stepped = false;
        while !self.frontier.is_empty() {
            let tried: Vec<(u32, Oid)> = self.frontier.keys().rev().copied().collect();
            let mut put_down = false;
            for at in tried {
                match self.step(at) {
                    Err(Error::Limit(READ | reader::STEPS)) if stepped => return Ok(()),
                    other => put_down = other?,
                }
                if put_down {
                    break;
                }
            }
            match (put_down, stepped) {
                (true, _) => stepped = true,
                (false, true) => break,
                (false, false) => return Err(Error::Limit(READ)),
            }
        }
        Ok(())
    }
}

/// The search as a request begins it: at the commit asked about with every
/// entry of the window, or where `more` says an earlier answer ended. What
/// `more` says is held to what an answer could have said: an entry is sought
/// at a commit that has it as the one asked about does.
fn begun(search: &mut Search, begun: Vec<(ObjectId, Vec<usize>)>) -> Result<()> {
    for (commit, sought) in begun {
        let info = search.reader.known(&raw(commit))?;
        let here = search.directory(raw(commit), &info.tree)?;
        let here = here.ok_or(Error::Precondition(CURSOR))?;
        let (_, other) = search.held(here, sought.clone())?;
        if !other.is_empty() {
            return Err(Error::Precondition(CURSOR));
        }
        search.seek(raw(commit), sought)?;
    }
    Ok(())
}

/// What a request asks for of the directory `target` at `raw_path`: the
/// window of its entries after the first `after`, where the search begins
/// for which of them, and whether some are of a path longer than is told,
/// which no answer seeks.
type Asked = (std::ops::Range<usize>, Vec<(ObjectId, Vec<usize>)>, bool);
fn asked(
    target: &Tree,
    raw_path: &[u8],
    (commit, after): (ObjectId, usize),
    more: &str,
) -> Result<Asked> {
    let window = after..target.entries.len().min(after + WINDOW);
    let fits = |index: &usize| pathed(raw_path, &target.entries[*index].name).is_some();
    let from = match more {
        "" => vec![(commit, window.clone().filter(fits).collect())],
        more => read(more, &window)?,
    };
    if from.iter().any(|(_, sought)| !sought.iter().all(fits)) {
        return Err(Error::Precondition(CURSOR));
    }
    let left_out = !window.clone().all(|index| fits(&index));
    Ok((window, from, left_out))
}

/// [`last_changed`] of the objects of a view, the commits `more` names
/// held to what the refs lead to already.
pub(super) fn of(
    objects: &dyn Objects,
    (commit, gone): (ObjectId, Option<&AtomicBool>),
    (path, after): (&str, usize),
    more: &str,
) -> Result<LastPage> {
    let raw_path = path_bytes(path)?;
    let mut reader = Reader::new(objects, gone);
    let (commit, oid, directory) = reader.at(commit, &raw_path)?;
    if !directory {
        return Err(Error::Precondition("tree path is not a directory"));
    }
    let target = reader.tree(oid)?;
    if after > target.entries.len() {
        return Err(Error::Precondition("tree page"));
    }
    let (window, from, entries_truncated) = asked(&target, &raw_path, (commit, after), more)?;
    let mut search = Search {
        reader: &mut Reader::new(objects, gone).within_steps(CHECKED),
        trees: Trees::default(),
        path: &raw_path,
        target: &target,
        frontier: Frontier::new(),
        found: Vec::new(),
        owed: Owed::default(),
    };
    begun(&mut search, from)?;
    search.reader.allow(STEPS);
    search.run()?;
    let (mut frontier, mut found) = (search.frontier, search.found);
    found.sort_unstable();
    let mut reader = Reader::new(objects, gone);
    let (entries, commits, untold) = told(&mut reader, (&raw_path, &target), found)?;
    for (index, by) in untold {
        let generation = reader.known(&by)?.generation;
        frontier.entry((generation, by)).or_default().push(index);
    }
    Ok(LastPage {
        commit: commit.to_string(),
        path: path.into(),
        display_path: display(&raw_path),
        entries,
        entries_truncated,
        commits,
        pending: frontier.values().map(Vec::len).sum(),
        more: (!frontier.is_empty()).then(|| written(&frontier)),
        next: (window.end < target.entries.len()).then(|| window.end.to_string()),
    })
}

/// The commits that last changed the entries of the directory at `path` of
/// `commit`: those of the two hundred from the one after the first `after` on
/// that are found within the work one answer does. With `more` as an earlier
/// answer gave it, the search goes on where that one ended.
pub fn last_changed(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (commit, gone): (ObjectId, Option<&AtomicBool>),
    at: (&str, usize),
    more: &str,
) -> Result<LastPage> {
    let view = reached::led_to(store, credential, repository, (commit, gone))?;
    // the commits a search goes on from are a caller's word: each is one the
    // refs lead to, or nothing is answered
    let named = more
        .split(',')
        .filter_map(|item| item.split_once(':')?.0.parse().ok());
    for commit in named.collect::<Vec<ObjectId>>() {
        reached::held(store, &view, (commit, gone))?;
    }
    of(&Stored(store, &view), (commit, gone), at, more)
}
