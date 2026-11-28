//! Which two sides a diff is of: the index and the files, a commit and
//! either of them, or two commits.

use std::collections::BTreeMap;

use super::listed::OfIndex;
use super::worktree::Worktree;
use super::*;
use crate::rev_or_path::{Tells, Words};

/// What a diff is asked for.
#[derive(Default)]
pub struct DiffRequest<'a> {
    /// revisions, then paths. No revision is for the index against the
    /// files, one for that commit against the files, two or `A..B` for
    /// one commit against another, `A...B` for what B has changed since
    /// the two parted; with paths, only what changed at them
    pub words: Words<'a>,
    /// the index in place of the files
    pub cached: bool,
    pub json: bool,
    pub semantic: bool,
    /// a summary in place of the patch
    pub summary: Option<Summary>,
    /// the letters of `--diff-filter`: which files a summary of names lists
    pub filter: Option<&'a str>,
}

/// What a diff prints in place of the patch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Summary {
    /// the path of each file that changed
    NameOnly,
    /// a letter for how it changed, and its path
    NameStatus,
    /// how many lines changed in each, and in all
    Stat,
}

/// The two sides of a diff.
pub(super) struct Sides {
    pub(super) old: Vec<WorkEntry>,
    pub(super) new: Vec<WorkEntry>,
    /// what the new side is read with where it is the working tree
    pub(super) disk: Option<Worktree>,
    /// a file only the new side has is part of the diff: not between the
    /// index and the files, where such a file is untracked
    pub(super) added: bool,
    /// which side is the index, where one is
    pub(super) index: OfIndex,
}

impl NativeRepo<'_> {
    fn diff_commit(&self, rev: &str) -> Res<ObjectId> {
        self.commit_named(rev)?
            .ok_or_else(|| reset::not_a_revision(rev))
    }

    /// The tracked files as the working tree has them: the entries of the
    /// index, those of the files that differ put in their place.
    fn worktree_entries(&self) -> Res<(Vec<WorkEntry>, Worktree)> {
        let (staged, changed, disk) = self.worktree_sides()?;
        let index = self.index()?;
        let whole = index_entries(&index).into_iter();
        let mut entries: BTreeMap<BString, WorkEntry> =
            whole.map(|e| (e.path.clone(), e)).collect();
        // `staged` holds the paths whose file changed or is gone
        for entry in staged {
            entries.remove(&entry.path);
        }
        entries.extend(changed.into_iter().map(|e| (e.path.clone(), e)));
        self.put_files_in_conflict(&index, &disk, &mut entries)?;
        Ok((entries.into_values().collect(), disk))
    }

    /// Puts in `entries` each path in conflict as what its file holds,
    /// where there is one, in place of what the index has for it.
    fn put_files_in_conflict(
        &self,
        index: &Index,
        disk: &Worktree,
        entries: &mut BTreeMap<BString, WorkEntry>,
    ) -> Res<()> {
        let unmerged = || index.entries.iter().filter(|entry| entry.stage() != 0);
        for entry in unmerged() {
            entries.remove(&entry.path);
        }
        for entry in unmerged() {
            let there = entry.path.to_path().map(|path| self.root.join(path));
            if entries.contains_key(&entry.path)
                || !there.is_ok_and(|file| file.symlink_metadata().is_ok())
            {
                continue;
            }
            let mut file = WorkEntry {
                path: entry.path.clone(),
                oid: entry.oid,
                mode: entry.mode,
            };
            let stored = self.worktree_bytes(&file, disk)?;
            file.oid = ObjectId::hash_object(self.store.algo()?, ObjectKind::Blob, &stored);
            entries.insert(file.path.clone(), file);
        }
        Ok(())
    }

    /// The sides the revisions among `words` and `cached` ask for, and the
    /// paths among them.
    pub(super) fn diff_sides<'a>(
        &self,
        words: &Words<'a>,
        cached: bool,
    ) -> Res<(Sides, &'a [String])> {
        let commit = |rev: &str| self.names_commit(rev);
        let tells = Tells {
            revision: |word: &str| match crate::log_range::sides(word) {
                Some((left, right, _)) => Ok(commit(left)? && commit(right)?),
                None => commit(word),
            },
            file: |word: &str| self.file_named(word),
        };
        let (revs, paths) = words.revisions_then_paths(&tells)?;
        Ok((self.sides_of(revs, cached)?, paths))
    }

    fn sides_of(&self, revs: &[String], cached: bool) -> Res<Sides> {
        let sides = |old, new, disk, added, index| Sides {
            old,
            new,
            disk,
            added,
            index,
        };
        let between = |old: ObjectId, new: ObjectId| -> Res<Sides> {
            let (old, new) = (self.commit_entries(old)?, self.commit_entries(new)?);
            Ok(sides(old, new, None, true, OfIndex::No))
        };
        let range = match revs {
            [one] => crate::log_range::sides(one),
            _ => None,
        };
        match (revs, range, cached) {
            ([], _, true) => {
                let staged = self.staged_changes()?;
                let side = |pick: fn(alt_worktree::Staged) -> Option<WorkEntry>| {
                    staged.iter().cloned().filter_map(pick).collect()
                };
                Ok(sides(
                    side(|s| s.old),
                    side(|s| s.new),
                    None,
                    true,
                    OfIndex::New,
                ))
            }
            ([], _, false) => {
                let (old, new, disk) = self.worktree_sides()?;
                Ok(sides(old, new, Some(disk), false, OfIndex::Old))
            }
            (_, Some((left, right, false)), _) => {
                between(self.diff_commit(left)?, self.diff_commit(right)?)
            }
            (_, Some((left, right, true)), _) => {
                let (left, right) = (self.diff_commit(left)?, self.diff_commit(right)?);
                let bases = self.merge_bases(&[left], &[right])?;
                let base = bases
                    .first()
                    .ok_or_else(|| settings::fatal(format!("{}: no merge base", revs[0])))?;
                between(*base, right)
            }
            ([rev], None, true) => {
                let old = self.commit_entries(self.diff_commit(rev)?)?;
                Ok(sides(
                    old,
                    index_entries(&self.index()?),
                    None,
                    true,
                    OfIndex::New,
                ))
            }
            ([rev], None, false) => {
                let old = self.commit_entries(self.diff_commit(rev)?)?;
                let (new, disk) = self.worktree_entries()?;
                Ok(sides(old, new, Some(disk), true, OfIndex::No))
            }
            ([old, new], ..) => between(self.diff_commit(old)?, self.diff_commit(new)?),
            ([_, _, more, ..], ..) => Err(reset::not_a_revision(more)),
        }
    }
}
