//! The commit that last changed each entry of a directory.
//!
//! An entry was last changed by the nearest commit below the one asked about
//! that has it otherwise than each of its parents has, or that has no parent.
//! From a commit that has it as one of its parents does, the search goes on
//! to the first such parent, as `git log -- <path>` follows a history. The
//! entries of a directory are searched for together: the commits are gone
//! through from the latest down, each once, with the entries still sought at it.
use super::trees::{DIRECTORY, Trees};
use super::{READ, Reader, display, hex, path_bytes, reached, signed};
use crate::git_packs::{id, raw};
use alt_git_codec::{ObjectId, Tree};
use alt_pack_segment::Oid;
use alt_server_store::{Credential, Error, Result, Store};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// the entries of a directory one answer searches for
const WINDOW: usize = 200;
/// The commits one answer goes through. An entry not found by then is asked
/// for again with what the answer says to go on from.
const STEPS: usize = 2000;
const CURSOR: &str = "last change cursor";

#[derive(alt_json::ToJson)]
pub struct LastPage {
    pub(super) commit: String,
    pub(super) path: String,
    pub(super) display_path: String,
    /// the entries this answer found, in the order of the directory
    pub(super) entries: Vec<Last>,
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
    /// the first line of what the commit says
    pub(super) summary: String,
    /// when it was committed, in seconds since the epoch
    pub(super) at: Option<String>,
}

/// the commits the search is at, the latest last, each with the entries sought
/// at it by their places in the directory, in order
type Frontier = BTreeMap<(u32, Oid), Vec<usize>>;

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
    fn known(&self, commit: &Oid) -> Result<alt_pack_segment::CommitInfo> {
        let known = self.reader.view.segments.commit(commit);
        known.ok_or(Error::Integrity("commit of a history"))
    }
    /// the directory under the tree `root`, where the path is one there
    fn directory(&mut self, root: &Oid) -> Result<Option<ObjectId>> {
        let at = self.trees.at(self.reader, id(root), self.path)?;
        Ok(at.and_then(|(oid, mode)| (mode & 0o170000 == DIRECTORY).then_some(oid)))
    }
    fn seek(&mut self, commit: Oid, mut sought: Vec<usize>) -> Result<()> {
        let generation = self.known(&commit)?.generation;
        let at = self.frontier.entry((generation, commit)).or_default();
        at.append(&mut sought);
        at.sort_unstable();
        Ok(())
    }
    /// Goes through the latest commit of the frontier: each entry sought at it
    /// is found to be changed by it, or sought at one of its parents.
    fn step(&mut self) -> Result<()> {
        let Some((&(generation, commit), _)) = self.frontier.last_key_value() else {
            return Ok(());
        };
        let info = self.known(&commit)?;
        let here = self.directory(&info.tree)?;
        let mut sought = self.frontier[&(generation, commit)].clone();
        let mut moved = Vec::new();
        for parent in &info.parents {
            if sought.is_empty() {
                break;
            }
            let below = self.known(parent)?;
            let there = match below.tree == info.tree {
                true => here,
                false => self.directory(&below.tree)?,
            };
            let Some(there) = there else {
                continue;
            };
            if Some(there) == here {
                moved.push((*parent, std::mem::take(&mut sought)));
                break;
            }
            let tree = self.trees.tree(self.reader, there)?;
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
            sought = other;
            if !same.is_empty() {
                moved.push((*parent, same));
            }
        }
        // nothing is put down before all of the step was read
        self.frontier.remove(&(generation, commit));
        self.found
            .extend(sought.into_iter().map(|index| (index, commit)));
        for (parent, sought) in moved {
            self.seek(parent, sought)?;
        }
        Ok(())
    }
}

/// what an answer says to go on from: each commit with the entries sought at it
fn written(frontier: &Frontier) -> String {
    let mut all = Vec::new();
    for ((_, commit), sought) in frontier {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for index in sought {
            match runs.last_mut() {
                Some(run) if run.1 + 1 == *index => run.1 = *index,
                _ => runs.push((*index, *index)),
            }
        }
        let runs: Vec<String> = (runs.iter())
            .map(|(first, last)| match first == last {
                true => first.to_string(),
                false => format!("{first}-{last}"),
            })
            .collect();
        all.push(format!("{}:{}", id(commit), runs.join(".")));
    }
    all.join(",")
}

/// [`written`] read back: commits by their ids, and at each the places of
/// entries of `window`, no place twice.
fn read(more: &str, window: &std::ops::Range<usize>) -> Result<Vec<(ObjectId, Vec<usize>)>> {
    let bad = || Error::Precondition(CURSOR);
    let number = |text: &str| -> Result<usize> {
        let number = text.parse::<usize>().map_err(|_| bad())?;
        (number.to_string() == text && window.contains(&number))
            .then_some(number)
            .ok_or_else(bad)
    };
    let mut seen = vec![false; window.len()];
    let mut all = Vec::new();
    for item in more.split(',') {
        let (commit, runs) = item.split_once(':').ok_or_else(bad)?;
        let lower = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if commit.len() != 40 || !commit.bytes().all(lower) {
            return Err(bad());
        }
        let mut sought = Vec::new();
        for run in runs.split('.') {
            let (first, last) = run.split_once('-').unwrap_or((run, run));
            for index in number(first)?..=number(last)? {
                if std::mem::replace(&mut seen[index - window.start], true) {
                    return Err(bad());
                }
                sought.push(index);
            }
        }
        if sought.is_empty() {
            return Err(bad());
        }
        all.push((commit.parse().map_err(|_| bad())?, sought));
    }
    Ok(all)
}

/// The commits that last changed the entries of the directory at `path` of
/// `commit`: those of the two hundred from the one after the first `after` on
/// that are found within the commits one answer goes through. With `more` as
/// an earlier answer gave it, the search goes on where that one ended.
pub fn last_changed(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (commit, gone): (ObjectId, Option<&AtomicBool>),
    (path, after): (&str, usize),
    more: &str,
) -> Result<LastPage> {
    let raw_path = path_bytes(path)?;
    let view = reached::led_to(store, credential, repository, (commit, gone))?;
    let mut reader = Reader::new(store, &view);
    let (commit, oid, directory) = reader.at(commit, &raw_path)?;
    if !directory {
        return Err(Error::Precondition("tree path is not a directory"));
    }
    let target = reader.tree(oid)?;
    if after > target.entries.len() {
        return Err(Error::Precondition("tree page"));
    }
    let window = after..target.entries.len().min(after + WINDOW);
    let begun = match more {
        "" => vec![(commit, window.clone().collect())],
        more => read(more, &window)?,
    };
    drop(reader);
    for (commit, _) in &begun {
        reached::held(store, &view, (*commit, gone))?;
    }
    let mut search = Search {
        reader: &mut Reader::new(store, &view),
        trees: Trees::default(),
        path: &raw_path,
        target: &target,
        frontier: Frontier::new(),
        found: Vec::new(),
    };
    for (commit, sought) in begun {
        // an entry is sought at a commit that has it as the one asked about does
        let info = search.known(&raw(commit))?;
        let here = search.directory(&info.tree)?;
        let tree = here.map(|oid| search.trees.tree(search.reader, oid));
        let tree = tree.transpose()?.ok_or(Error::Precondition(CURSOR))?;
        if (sought.iter()).any(|index| !tree.entries.contains(&target.entries[*index])) {
            return Err(Error::Precondition(CURSOR));
        }
        search.seek(raw(commit), sought)?;
    }
    for step in 0..STEPS {
        if search.frontier.is_empty() {
            break;
        }
        if gone.is_some_and(|gone| gone.load(Relaxed)) {
            return Err(Error::Busy("the request is waited for no longer"));
        }
        match search.step() {
            // what an answer may read is used up: the next goes on from here
            Err(Error::Limit(READ)) if step > 0 => break,
            other => other?,
        }
    }
    let Search {
        reader,
        frontier,
        mut found,
        ..
    } = search;
    found.sort_unstable();
    let mut said: BTreeMap<Oid, (String, Option<String>)> = BTreeMap::new();
    let mut entries = Vec::new();
    for (index, by) in found {
        if let std::collections::btree_map::Entry::Vacant(unsaid) = said.entry(by) {
            let read = reader.commit(id(&by))?.1;
            let first = (read.message().split(|b| *b == b'\n').next()).unwrap_or_default();
            let [_, committer] = signed::lines(&read);
            unsaid.insert((display(first), committer.signer.at));
        }
        let (summary, at) = said[&by].clone();
        let name = &target.entries[index].name;
        let whole = match raw_path.is_empty() {
            true => name.to_vec(),
            false => [&raw_path[..], b"/", name].concat(),
        };
        entries.push(Last {
            name: display(name),
            path: hex(&whole),
            commit: id(&by).to_string(),
            summary,
            at,
        });
    }
    Ok(LastPage {
        commit: commit.to_string(),
        path: path.into(),
        display_path: display(&raw_path),
        entries,
        pending: frontier.values().map(Vec::len).sum(),
        more: (!frontier.is_empty()).then(|| written(&frontier)),
        next: (window.end < target.entries.len()).then(|| window.end.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_search_goes_on_from_is_read_back_as_it_was_written() {
        let commit = |n: u8| -> Oid { [n; 20] };
        let mut frontier = Frontier::new();
        frontier.insert((7, commit(1)), vec![200, 201, 202, 250]);
        frontier.insert((9, commit(2)), vec![203]);
        let more = written(&frontier);
        let (one, two) = ("01".repeat(20), "02".repeat(20));
        assert_eq!(more, format!("{one}:200-202.250,{two}:203"));
        let back = read(&more, &(200..400)).unwrap();
        assert_eq!(back[0], (id(&commit(1)), vec![200, 201, 202, 250]));
        assert_eq!(back[1], (id(&commit(2)), vec![203]));
        for bad in [
            String::new(),
            format!("{one}:"),
            format!("{one}:199"),
            format!("{one}:400"),
            format!("{one}:0200"),
            format!("{one}:202-200"),
            format!("{one}:200-202,{two}:202"),
            format!("{one}:200,"),
            format!("{}:200", &one[1..]),
            format!("{}:200", one.to_uppercase().replace('0', "A")),
            format!("{one}200"),
        ] {
            let read = read(&bad, &(200..400));
            assert!(matches!(read, Err(Error::Precondition(CURSOR))), "{bad}");
        }
    }
}
