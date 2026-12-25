//! A change to the index and to files of the working tree that a command
//! works out path by path, made the way a checkout is: its intent in the
//! log first, with what was there kept, so that it is finished when cut
//! short and taken back by `alt undo`.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::checkout_files::apart::{Coming, respell};
use super::checkout_recovery::{CheckoutIntent, EMPTY_DIRECTORY, FileChange, FileState};
use super::*;
use recovery::canonical_index;

mod named;

/// What a command leaves in the index and puts into the working tree.
pub(super) struct TreeEdit {
    /// the whole index to come, every stage of every path
    pub(super) index: Vec<IndexEntry>,
    /// what is put at each path written
    pub(super) files: Vec<(BString, Put)>,
    /// whether it makes the tree that of a commit
    pub(super) whole: bool,
}

/// What an edit puts at a path of the working tree.
pub(super) enum Put {
    /// the file an entry is checked out as
    Entry(WorkEntry),
    /// a file as it was found elsewhere in the tree, whatever the index
    /// has for it
    Found(FileState),
    /// nothing: the file that is there is removed
    Nothing,
    /// nothing: the directory that is there, which holds nothing, is removed
    NoDirectory,
}

/// An edit found free to be made: its intent, and the paths at which the
/// index or a file changes.
pub(super) type Planned = (CheckoutIntent, Vec<BString>);

impl TreeEdit {
    /// An edit that starts from `index` and writes no file.
    pub(super) fn of(index: Index) -> Self {
        TreeEdit {
            index: index.entries,
            files: Vec::new(),
            whole: false,
        }
    }

    /// Puts `entry` in place of every stage the index has at `path`, or
    /// nothing where there is none.
    pub(super) fn stage(&mut self, path: &BString, entry: Option<&WorkEntry>) {
        self.index.retain(|e| e.path != *path);
        self.index.extend(entry.map(|w| stage_entry(w, 0)));
    }

    /// Has the file at `path` written as `entry` is checked out, or
    /// removed where there is none.
    pub(super) fn write(&mut self, path: &BString, entry: Option<&WorkEntry>) {
        let put = entry.map_or(Put::Nothing, |entry| Put::Entry(entry.clone()));
        self.files.push((path.clone(), put));
    }
}

/// The index entries a checkout of `entries` leaves.
pub(super) fn fresh(entries: &[WorkEntry]) -> Vec<IndexEntry> {
    entries.iter().map(|entry| stage_entry(entry, 0)).collect()
}

/// The paths at which two lists of index entries differ.
fn differing(before: &[IndexEntry], after: &[IndexEntry]) -> BTreeSet<BString> {
    let key = |e: &IndexEntry| (e.path.clone(), e.stage());
    let state = |e: &IndexEntry| (e.mode, e.oid, e.flags, e.extended_flags);
    let of = |entries: &[IndexEntry]| -> HashMap<_, _> {
        entries.iter().map(|e| (key(e), state(e))).collect()
    };
    let (was, now) = (of(before), of(after));
    let mut paths: BTreeSet<BString> = BTreeSet::new();
    for (at, state) in &was {
        if now.get(at) != Some(state) {
            paths.insert(at.0.clone());
        }
    }
    for (at, state) in &now {
        if was.get(at) != Some(state) {
            paths.insert(at.0.clone());
        }
    }
    paths
}

/// The files an edit writes and removes, and the paths of the index it
/// leaves, as a checkout is told of to a file system that takes names
/// differing in case for one. A path it brings into the index `before`
/// without a file comes as one with a file does: the index is that of a
/// tree, which is to stand here.
fn coming<'a>(files: &'a [(BString, Put)], index: &'a Index, before: &Index) -> Coming<'a> {
    let submodule = |put: &Put| match put {
        Put::Entry(entry) => entry.mode == 0o160000,
        Put::Found(state) => state.mode == 0o160000,
        Put::Nothing | Put::NoDirectory => false,
    };
    let removed = |(_, put): &&(BString, Put)| matches!(put, Put::Nothing | Put::NoDirectory);
    let written = |file: &&(BString, Put)| !removed(file);
    let had: HashSet<&BString> = before.entries.iter().map(|e| &e.path).collect();
    let among: HashSet<&BString> = files.iter().map(|(path, _)| path).collect();
    let staged = index.entries.iter();
    let staged = staged.filter(|e| !had.contains(&e.path) && !among.contains(&e.path));
    Coming {
        come: files
            .iter()
            .filter(written)
            .map(|(p, put)| (p, submodule(put)))
            .chain(staged.map(|e| (&e.path, e.mode == 0o160000)))
            .collect(),
        leave: files.iter().filter(removed).map(|(p, _)| p).collect(),
        held: index.entries.iter().map(|e| &e.path).collect(),
        new: index
            .entries
            .iter()
            .map(|e| &e.path)
            .chain(files.iter().filter(written).map(|(p, _)| p))
            .filter(|p| !had.contains(p))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
    }
}

impl NativeRepo<'_> {
    /// What an edit finds at `path`, where it leaves `after`: looked at
    /// as a directory that holds nothing where the edit is of one,
    /// `hollow` where it takes one away.
    fn found_before(
        &self,
        path: &BString,
        hollow: bool,
        after: Option<&FileState>,
        owned: &dyn Fn(&[u8]) -> bool,
    ) -> Res<Option<FileState>> {
        let of = |mode| after.is_some_and(|state| state.mode == mode);
        match hollow || of(EMPTY_DIRECTORY) {
            true => self.observed_directory(path, true, owned),
            false => self.observed(path, true, of(0o160000), owned),
        }
    }

    /// What the files of an edit are written under, and how a scan
    /// stores them afterwards. They are written, as by git, under the
    /// attribute files the edit itself puts into the tree and, in a
    /// directory where it puts none, the one the index to come has.
    fn edit_attributes(
        &self,
        files: &[(BString, Put)],
        index: &Index,
        whole: bool,
    ) -> Res<(convert::Converter, tree_state::Rescan)> {
        let mut coming = Vec::new();
        for (path, put) in files {
            let Some(dir) = tree_state::attributes_dir(path) else {
                continue;
            };
            let content = match put {
                Put::Entry(entry) => self.attributes_of(entry)?,
                Put::Found(state) if state.mode & 0o170000 == 0o100000 => {
                    Some(self.read_snapshot(&state.contents)?)
                }
                Put::Found(_) | Put::Nothing | Put::NoDirectory => None,
            };
            coming.push((dir.to_vec(), content));
        }
        let mut under = coming.clone();
        for e in index.entries.iter().filter(|e| e.stage() == 0) {
            let dir = tree_state::attributes_dir(&e.path);
            let put = |dir: &&[u8]| coming.iter().any(|(at, c)| at == dir && c.is_some());
            let dir = dir.filter(|dir| !put(dir));
            if let (Some(dir), 0o100644 | 0o100755) = (dir, e.mode) {
                under.push((dir.to_vec(), Some(self.blob_bytes(e.oid)?)));
            }
        }
        let held = under
            .iter()
            .filter_map(|(d, c)| Some((d.as_slice(), c.as_deref()?)));
        let attrs = self.converter_under(&held.collect::<Vec<_>>())?;
        Ok((attrs, self.rescan(&coming, whole)?))
    }

    /// What making `edit` changes, as the intent of a checkout: the index
    /// to come, and for each path written the file that is there and the
    /// one to come, and the paths at which either differs from what is
    /// there. Nothing is written to the working tree or the index.
    pub(super) fn edit_intent(&mut self, mut edit: TreeEdit) -> Res<Planned> {
        let before = self.index()?;
        edit.index
            .sort_by(|a, b| a.path.cmp(&b.path).then(a.stage().cmp(&b.stage())));
        let index = Index {
            version: 2,
            entries: edit.index,
            extensions: Vec::new(),
        };
        index_file::ensure_sound(&index)?;
        let mut touched = differing(&before.entries, &index.entries);
        let written = edit.files.iter().map(|(path, _)| path);
        for path in written.chain(&touched) {
            self.ensure_path_allowed(path)?;
        }
        // the index to come may name blobs this command stored
        self.store.odb.flush_synced()?;
        let (attrs, rescan) = self.edit_attributes(&edit.files, &index, edit.whole)?;
        let among: HashSet<&[u8]> = edit.files.iter().map(|(p, _)| p.as_slice()).collect();
        let coming = coming(&edit.files, &index, &before);
        let respelled = self.edit_apart(&coming, &before)?;
        let owned = |p: &[u8]| among.contains(p) || respelled.contains_key(p);
        let mut changes = Vec::new();
        let mut planned = HashMap::new();
        for (path, put) in &edit.files {
            let after = match put {
                Put::Entry(entry) => {
                    let (state, file) = self.target_state(entry, &attrs, &rescan)?;
                    planned.extend(file.map(|file| (path.to_vec(), file)));
                    Some(state)
                }
                Put::Found(state) => Some(state.clone()),
                Put::Nothing | Put::NoDirectory => None,
            };
            let hollow = matches!(put, Put::NoDirectory);
            let before = self.found_before(path, hollow, after.as_ref(), &owned)?;
            if before != after {
                touched.insert(path.clone());
                changes.push(FileChange {
                    path: path.to_vec(),
                    before,
                    after,
                });
            }
        }
        respell(&mut changes, &respelled);
        self.keep_respelled(&mut changes, coming.come.iter().map(|(path, _)| *path))?;
        let algo = self.store.algo()?;
        let index_after = self.snapshot(&canonical_index(index, algo))?;
        touched.extend(self.plan(index_after.clone(), planned, (&attrs, rescan), &mut changes)?);
        let intent = CheckoutIntent {
            version: 1,
            workspace: self.workspace_identity()?,
            request_id: self.request_id.map(|id| crate::machine::hex(&id)),
            index_before: self.snapshot(&canonical_index(before, algo))?,
            index_after,
            files: changes,
        };
        Ok((intent, touched.into_iter().collect()))
    }

    /// Makes `edit` as one operation the log calls `verb`, together with
    /// the ref changes `refs` where there are any. An edit that changes
    /// nothing leaves no record but that of its ref changes. Returns the
    /// paths at which the index or a file changed.
    pub(super) fn apply_edit(
        &mut self,
        verb: &str,
        refs: &[RefChange],
        edit: TreeEdit,
    ) -> Res<Vec<BString>> {
        self.ensure_writable(verb)?;
        let planned = self.edit_intent(edit)?;
        self.apply_planned(verb, refs, planned, None)
    }

    /// Makes an edit that [`edit_intent`](Self::edit_intent) found
    /// nothing to refuse.
    pub(super) fn apply_planned(
        &mut self,
        verb: &str,
        refs: &[RefChange],
        (intent, touched): Planned,
        check: Option<&alt_refs::StateCheck<'_>>,
    ) -> Res<Vec<BString>> {
        use recovery::RefEffects;
        match (refs.is_empty(), touched.is_empty()) {
            (true, true) => {}
            (true, false) => {
                let prepared = self.record_checkout(verb, &intent)?;
                self.apply_prepared_checkout(prepared, &intent)?;
            }
            (false, true) => {
                self.commit_refs_checked(verb, refs, RefEffects::RefsOnly, check)?;
            }
            (false, false) => {
                // whatever refuses the files refuses before the refs move
                self.ensure_directories_replaceable(&intent)?;
                self.checkout_intent = Some(intent.clone());
                let result = self.commit_refs_checked(verb, refs, RefEffects::Checkout, check);
                self.checkout_intent = None;
                self.apply_prepared_checkout(result?, &intent)?;
            }
        }
        Ok(touched)
    }
}
