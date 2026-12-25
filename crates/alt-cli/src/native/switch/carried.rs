//! What is not committed going along as HEAD moves from one tree to
//! another, as git's two-way merge has it.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::super::checkout_files::apart::Coming;
use super::super::*;

/// The entry at each path of `entries`.
fn by_path(entries: &[WorkEntry]) -> BTreeMap<&BString, &WorkEntry> {
    entries.iter().map(|e| (&e.path, e)).collect()
}

fn same(a: Option<&WorkEntry>, b: Option<&WorkEntry>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.oid == b.oid && a.mode == b.mode,
        _ => false,
    }
}

/// The index after HEAD goes from the tree `head` to the tree `target`
/// with what is staged in `index` kept, as git's two-way merge has it: a
/// path the two trees agree on stays as it is staged, and one they
/// differ on takes the target's entry where nothing is staged there and
/// its file is not among the `dirty`. With it the paths where a change
/// would be lost, which stay as they are staged.
fn carried(
    head: &[WorkEntry],
    target: &[WorkEntry],
    index: &[WorkEntry],
    dirty: &HashSet<&BString>,
) -> (Vec<WorkEntry>, Vec<BString>) {
    let (head, target, index) = (by_path(head), by_path(target), by_path(index));
    let paths: BTreeSet<&BString> = head
        .keys()
        .chain(target.keys())
        .chain(index.keys())
        .copied()
        .collect();
    let (mut kept, mut lost) = (Vec::new(), Vec::new());
    for path in paths {
        let (h, t, i) = (
            head.get(path).copied(),
            target.get(path).copied(),
            index.get(path).copied(),
        );
        if same(h, t) || same(i, t) {
            kept.extend(i.cloned());
        } else if same(i, h) && !dirty.contains(path) {
            kept.extend(t.cloned());
        } else {
            kept.extend(i.cloned());
            lost.push(path.clone());
        }
    }
    (kept, lost)
}

/// git's list of what differs from the commit switched to: a letter and
/// the path, for each path of `index` or with a file among `dirty` or
/// `gone` that is not as the tree `target` has it.
fn local_changes(
    target: &[WorkEntry],
    index: &[WorkEntry],
    dirty: &HashSet<&BString>,
    gone: &HashSet<&BString>,
) -> Vec<(char, BString)> {
    let (target, index) = (by_path(target), by_path(index));
    let paths: BTreeSet<&BString> = target.keys().chain(index.keys()).copied().collect();
    let mut changes = Vec::new();
    for path in paths {
        let (t, i) = (target.get(path).copied(), index.get(path).copied());
        let letter = match (t, i) {
            (None, _) => 'A',
            (Some(_), None) => 'D',
            (Some(_), Some(_)) if gone.contains(path) => 'D',
            (Some(_), Some(_)) if !same(t, i) || dirty.contains(path) => 'M',
            _ => continue,
        };
        changes.push((letter, path.clone()));
    }
    changes
}

/// The index a move of HEAD leaves, and git's list of what then differs
/// from the commit it moved to: a letter and the path.
pub(in crate::native) type Carried = (Vec<WorkEntry>, Vec<(char, BString)>);

/// The words of a refusal to move HEAD over what is not committed: the
/// command as git names it, and what git says to do first.
pub(in crate::native) struct Words {
    pub verb: &'static str,
    pub commit_first: &'static str,
    pub move_first: &'static str,
}

pub(in crate::native) const SWITCH: Words = Words {
    verb: "checkout",
    commit_first: "Please commit your changes or stash them before you switch branches.",
    move_first: "Please move or remove them before you switch branches.",
};

pub(in crate::native) const MERGE: Words = Words {
    verb: "merge",
    commit_first: "Please commit your changes or stash them before you merge.",
    move_first: "Please move or remove them before you merge.",
};

impl NativeRepo<'_> {
    /// The index HEAD is left with as it goes from the tree `head` to
    /// the tree `target` with `old` staged, and git's list of what then
    /// differs from `target`. Refused in `words`, with the paths named,
    /// where a change that is not committed or a file that is not
    /// tracked would be written over, and by itself where the file of
    /// another tracked path would be.
    pub(in crate::native) fn carry(
        &self,
        head: &[WorkEntry],
        target: &[WorkEntry],
        old: &[WorkEntry],
        words: &Words,
    ) -> Res<Carried> {
        let state = self.tree_state(alt_worktree::Untracked::No)?;
        // what a submodule has checked out is nothing a checkout writes over
        let changed = state.delta.changed.iter().filter(|w| w.mode != 0o160000);
        let dirty: HashSet<&BString> = changed.map(|w| &w.path).collect();
        let gone: HashSet<&BString> = state.delta.deleted.iter().collect();
        let (kept, lost) = carried(head, target, old, &dirty);
        // a file two paths of the index have is not this move's to write
        let (was, will) = (by_path(head), by_path(target));
        let moved = |e: &&WorkEntry| !same(was.get(&e.path).copied(), will.get(&e.path).copied());
        let moved = old.iter().filter(moved).map(|e| &e.path);
        let stay = old.iter().map(|e| &e.path);
        self.ensure_none_shared(moved, stay.filter(|path| will.contains_key(path)))?;
        let standing = self.standing_in_the_way_of(old, &kept)?;
        // git names every kind before it gives up
        let mut said = String::new();
        if !lost.is_empty() {
            let what = "Your local changes to the following files";
            said += &said::overwritten(what, &lost, words.verb, words.commit_first);
        }
        said += &said::standing(&standing, words);
        if !said.is_empty() {
            return Err(said::refused(&format!("{said}Aborting\n"), 1));
        }
        let changes = local_changes(target, &kept, &dirty, &gone);
        Ok((kept, changes))
    }

    /// The entries of the index, refused as git refuses a checkout where
    /// one is in conflict.
    pub(super) fn merged_index(&self) -> Res<Vec<WorkEntry>> {
        let index = self.index()?;
        if let Some(unmerged) = index.entries.iter().find(|e| e.stage() > 0) {
            let said = format!(
                "{}: needs merge\nerror: you need to resolve your current index first\n",
                unmerged.path
            );
            return Err(said::refused(&said, 1));
        }
        Ok(index_entries(&index))
    }

    /// Refuses, as git does, a checkout that carries what is not
    /// committed from an index with paths in conflict, each of which it
    /// names on stdout but in JSON.
    pub(super) fn ensure_resolved(
        &self,
        local: Local,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        if local != Local::Carried {
            return Ok(());
        }
        let index = self.index()?;
        let mut unmerged: Vec<&BString> = index
            .entries
            .iter()
            .filter(|e| e.stage() > 0)
            .map(|e| &e.path)
            .collect();
        if unmerged.is_empty() {
            return Ok(());
        }
        unmerged.dedup();
        for path in unmerged.iter().filter(|_| !json) {
            writeln!(out, "{path}: needs merge")?;
        }
        let said = "error: you need to resolve your current index first\n";
        Err(said::refused(said, 1))
    }

    /// What is left that differs from `commit` where a checkout keeps
    /// HEAD at it, as a switch there would say it.
    pub(super) fn left_at(&self, commit: ObjectId) -> Res<Vec<(char, BString)>> {
        let tree = self.commit_entries(commit)?;
        let old = self.merged_index()?;
        Ok(self.carry(&tree, &tree, &old, &SWITCH)?.1)
    }

    /// [`carry`](Self::carry) for a move HEAD makes after another within
    /// one command: the files are still where the first move found them,
    /// so what stands in the way of this one is not looked for here.
    pub(in crate::native) fn carry_on(
        &self,
        head: &[WorkEntry],
        target: &[WorkEntry],
        old: &[WorkEntry],
        words: &Words,
    ) -> Res<Vec<WorkEntry>> {
        let state = self.tree_state(alt_worktree::Untracked::No)?;
        let changed = state.delta.changed.iter().filter(|w| w.mode != 0o160000);
        let dirty: HashSet<&BString> = changed.map(|w| &w.path).collect();
        let (kept, lost) = carried(head, target, old, &dirty);
        if lost.is_empty() {
            return Ok(kept);
        }
        let what = "Your local changes to the following files";
        let said = said::overwritten(what, &lost, words.verb, words.commit_first);
        Err(said::refused(&format!("{said}Aborting\n"), 1))
    }

    /// Refuses, in `words`, where a file nothing tracks stands where the
    /// index `kept` has a path the index `old` has not.
    pub(in crate::native) fn ensure_none_stands(
        &self,
        old: &[WorkEntry],
        kept: &[WorkEntry],
        words: &Words,
    ) -> Res<()> {
        self.ensure_none_stands_or(old, kept, words, ("", 1))
    }

    /// [`ensure_none_stands`](Self::ensure_none_stands), with the line
    /// git ends its refusal with and the status it ends with.
    pub(in crate::native) fn ensure_none_stands_or(
        &self,
        old: &[WorkEntry],
        kept: &[WorkEntry],
        words: &Words,
        (last, code): (&str, u8),
    ) -> Res<()> {
        let standing = self.standing_in_the_way_of(old, kept)?;
        let said = said::standing(&standing, words);
        match said.is_empty() {
            true => Ok(()),
            false => Err(said::refused(&format!("{said}Aborting\n{last}"), code)),
        }
    }

    /// What nothing tracks that stands where `kept` has a path the index
    /// `old` has not. Refused where a path of `kept` is to be where the
    /// file of another tracked path is.
    fn standing_in_the_way_of(
        &self,
        old: &[WorkEntry],
        kept: &[WorkEntry],
    ) -> Res<checkout_plan::Standing> {
        let staged = by_path(old);
        let both = old.iter().map(|e| e.path.as_slice()).collect();
        let coming = Coming::of(old, kept, &both);
        let respelled = self.kept_apart(&coming)?;
        let tracked =
            |path: &[u8]| staged.contains_key(&BString::from(path)) || respelled.contains_key(path);
        let new = kept.iter().filter(|e| !staged.contains_key(&e.path));
        // a submodule comes where its directory is, whatever that holds
        let in_place =
            |e: &&WorkEntry| e.mode == 0o160000 && self.abs(&e.path).is_ok_and(|at| at.is_dir());
        let come = new.filter(|e| !in_place(e)).map(|e| &e.path);
        let mut standing = self.standing_where(come, &tracked, &coming.leave)?;
        standing.files.sort();
        standing.directories.sort();
        self.ensure_apart(standing.shared(), staged.keys().copied())?;
        Ok(standing)
    }
}
