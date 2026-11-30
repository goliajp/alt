//! The commit that last changed each entry of a directory.
//!
//! An entry was last changed by the nearest commit below the one asked about
//! that has it otherwise than each of its parents has, or that has no parent.
//! From a commit that has it as one of its parents does, the search goes on
//! to the first such parent, as `git log -- <path>` follows a history. The
//! entries of a directory are searched for together: the commits are gone
//! through from the latest down, each once, with the entries still sought at it.
use super::last_cursor::{CURSOR, Frontier, read, written};
use super::last_told::told;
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
/// could have said, which is not taken of the work of the search: more than
/// any an answer gives takes, two hundred commits each looked for down a path
/// of two thousand directories.
const CHECKED: u64 = 1_000_000;
/// The entries of a tree, sought or held against those sought, that are
/// gone through in one step of work.
const COMPARED: usize = 1024;
/// The first line of what a commit says is told up to this many bytes: a
/// line of a list, which a longer one does not fit.
pub(super) const SUMMARY: usize = 200;

#[derive(alt_json::ToJson)]
pub struct LastPage {
    pub(super) commit: String,
    pub(super) path: String,
    pub(super) display_path: String,
    /// the entries this answer found, in the order of the directory, each
    /// with the commit that last changed it
    pub(super) entries: Vec<Last>,
    /// entries of the window of a path longer than is told are sought by no answer
    pub(super) entries_truncated: bool,
    /// those commits, each once
    pub(super) commits: Vec<Told>,
    /// how many entries of the window are sought still
    pub(super) pending: usize,
    /// what to ask with for those, where there are any
    pub(super) more: Option<String>,
    /// where the window after this one begins, when this is not the last
    pub(super) next: Option<String>,
}
#[derive(alt_json::ToJson)]
pub(super) struct Last {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) commit: String,
}
#[derive(alt_json::ToJson)]
pub(super) struct Told {
    pub(super) commit: String,
    /// The first line of what the commit says, up to two hundred bytes of
    /// it; none of a commit too large to be read for it.
    pub(super) summary: Option<String>,
    /// when it was committed, in seconds since the epoch
    pub(super) at: Option<String>,
}

struct Search<'a, 'r> {
    reader: &'a mut Reader<'r>,
    trees: Trees,
    path: &'a [u8],
    /// the directory as the commit asked about has it
    target: &'a Tree,
    frontier: Frontier,
    found: Vec<(usize, Oid)>,
}
impl Search<'_, '_> {
    /// the directory under the tree `root`, where the path is one there
    fn directory(&mut self, root: &Oid) -> Result<Option<ObjectId>> {
        let at = self.trees.at(self.reader, id(root), self.path)?;
        Ok(at.and_then(|(oid, mode)| (mode & 0o170000 == DIRECTORY).then_some(oid)))
    }
    fn seek(&mut self, commit: Oid, mut sought: Vec<usize>) -> Result<()> {
        let generation = self.reader.known(&commit)?.generation;
        let at = self.frontier.entry((generation, commit)).or_default();
        at.append(&mut sought);
        at.sort_unstable();
        Ok(())
    }
    /// Which of `sought` the directory `there` has as the one asked about has
    /// them, and which it has otherwise or not at all.
    fn held(&mut self, there: ObjectId, sought: Vec<usize>) -> Result<(Vec<usize>, Vec<usize>)> {
        let tree = self.trees.tree(self.reader, there)?;
        let gone_through = (tree.entries.len() + sought.len()) / COMPARED;
        self.reader.spend(1 + gone_through as u64)?;
        let (mut same, mut other, mut at) = (Vec::new(), Vec::new(), 0);
        for index in sought {
            let entry = &self.target.entries[index];
            while at < tree.entries.len() && tree.entries[at].tree_order(entry).is_lt() {
                at += 1;
            }
            match tree.entries.get(at) == Some(entry) {
                true => same.push(index),
                false => other.push(index),
            }
        }
        Ok((same, other))
    }
    /// Goes through the latest commit of the frontier: each entry sought at it
    /// is found to be changed by it, or sought at one of its parents. Nothing
    /// is put down before all of the step was read and counted.
    fn step(&mut self) -> Result<()> {
        let Some((&(generation, commit), _)) = self.frontier.last_key_value() else {
            return Ok(());
        };
        self.reader.spend(1)?;
        let info = self.reader.known(&commit)?;
        let here = self.directory(&info.tree)?;
        let mut sought = self.frontier[&(generation, commit)].clone();
        let mut moved = Vec::new();
        for parent in &info.parents {
            if sought.is_empty() {
                break;
            }
            self.reader.spend(1)?;
            let below = self.reader.known(parent)?;
            let there = match below.tree == info.tree {
                true => here,
                false => self.directory(&below.tree)?,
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
        self.frontier.remove(&(generation, commit));
        self.found
            .extend(sought.into_iter().map(|index| (index, commit)));
        for (parent, sought) in moved {
            self.seek(parent, sought)?;
        }
        Ok(())
    }
    /// Steps until every entry is found, or the work of an answer is done:
    /// the next answer goes on from where this one is then. An answer that
    /// cannot take one step within its work is refused with that.
    fn run(&mut self) -> Result<()> {
        let mut stepped = false;
        while !self.frontier.is_empty() {
            match self.step() {
                Err(Error::Limit(READ | reader::STEPS)) if stepped => break,
                other => other?,
            }
            stepped = true;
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
        let here = search.directory(&info.tree)?;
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
