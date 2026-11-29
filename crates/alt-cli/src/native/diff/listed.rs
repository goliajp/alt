//! What a diff lists: the files that changed, those `--diff-filter`
//! keeps of them, and the paths in conflict where a side is the index.

use std::collections::BTreeMap;

use super::filter::Filter;
use super::worktree::Worktree;
use super::*;

/// Which side of a diff is the index, where one is: a path in conflict
/// has no one entry there to compare.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OfIndex {
    No,
    /// the index against the files
    Old,
    /// a commit against the index
    New,
}

/// A path in conflict.
pub(super) struct Conflict {
    pub(super) path: BString,
    /// against the files: our entry and theirs, where the side has the path
    pub(super) ours: Option<WorkEntry>,
    pub(super) theirs: Option<WorkEntry>,
    /// against the files: the file of the path as it would be stored,
    /// where one is there
    pub(super) file: Option<WorkEntry>,
    /// a directory is where its file was
    pub(super) directory: bool,
}

impl Conflict {
    /// Both sides have the path: its file is shown against the two.
    pub(super) fn of_both(&self) -> bool {
        self.ours.is_some() && self.theirs.is_some()
    }
}

/// One entry of what a diff lists.
pub(super) enum Listed<'a> {
    /// a path in conflict
    Unmerged(&'a Conflict),
    /// the file of a path in conflict against our side of it
    Ours(Pair<'a>, &'a Conflict),
    Changed(Pair<'a>),
}

impl Listed<'_> {
    /// The letter of its status.
    fn letter(&self) -> String {
        match self {
            Listed::Unmerged(_) => "U".to_owned(),
            Listed::Ours(pair, _) | Listed::Changed(pair) => letter(pair),
        }
    }

    fn path(&self) -> &BString {
        match self {
            Listed::Unmerged(conflict) => &conflict.path,
            Listed::Ours(pair, _) | Listed::Changed(pair) => pair.new_path,
        }
    }
}

/// The letter git has for how the file of `pair` changed, a rename with
/// how alike the two files are.
pub(super) fn letter(pair: &Pair<'_>) -> String {
    let kind = |w: &WorkEntry| w.mode & 0o170000;
    match (pair.old, pair.new) {
        (None, _) => "A".to_owned(),
        (_, None) => "D".to_owned(),
        _ if pair.old_path != pair.new_path => format!("R{:03}", pair.similarity.unwrap_or(100)),
        (Some(old), Some(new)) if kind(old) != kind(new) => "T".to_owned(),
        _ => "M".to_owned(),
    }
}

/// A path in conflict as the `diff --json` document has it: an entry of
/// the shape of a changed file, with nothing but its path and status.
pub(super) fn unmerged_json(path: &BString) -> crate::json::Json {
    use crate::json::Json;
    let mut fields = crate::json::path(path);
    fields.extend([
        ("status", Json::str("unmerged")),
        ("old_oid", Json::Null),
        ("new_oid", Json::Null),
        ("old_mode", Json::Null),
        ("new_mode", Json::Null),
        ("binary", Json::Bool(false)),
        ("hunks", Json::Array(Vec::new())),
        ("chunk_diff", Json::Null),
        ("perceptual_diff", Json::Null),
        ("part_diff", Json::Null),
        ("ast_diff", Json::Null),
    ]);
    Json::Object(fields)
}

/// A change in place.
fn plain<'c>(ch: &'c alt_worktree::Change<'c>) -> Pair<'c> {
    Pair {
        old_path: ch.path,
        new_path: ch.path,
        old: ch.old,
        new: ch.new,
        similarity: None,
    }
}

/// The files among `changes` that only one side has: those `removed`,
/// or those added.
fn of_one_side<'c>(
    changes: &'c [alt_worktree::Change<'c>],
    removed: bool,
) -> Vec<&'c alt_worktree::Change<'c>> {
    let one_sided = |ch: &&alt_worktree::Change| match (ch.old, ch.new) {
        (Some(_), None) => removed,
        (None, Some(_)) => !removed,
        _ => false,
    };
    changes.iter().filter(one_sided).collect()
}

impl NativeRepo<'_> {
    /// The paths in conflict among those `asked` for, where the diff has
    /// the index for a side; against the files, read with `disk`, with
    /// what the two sides and the file hold.
    pub(super) fn conflicts(
        &self,
        of: OfIndex,
        disk: Option<&Worktree>,
        asked: &dyn Fn(&BString) -> bool,
    ) -> Res<Vec<Conflict>> {
        if of == OfIndex::No {
            return Ok(Vec::new());
        }
        let mut found: BTreeMap<BString, (ObjectId, [Option<WorkEntry>; 2])> = BTreeMap::new();
        let index = self.index()?;
        for entry in index.entries.iter().filter(|entry| entry.stage() != 0) {
            let (_, sides) = found
                .entry(entry.path.clone())
                .or_insert((entry.oid, [None, None]));
            if let Some(side) = usize::from(entry.stage()).checked_sub(2) {
                sides[side] = Some(WorkEntry {
                    path: entry.path.clone(),
                    oid: entry.oid,
                    mode: entry.mode,
                });
            }
        }
        let mut conflicts = Vec::new();
        for (path, (any, [ours, theirs])) in found.into_iter().filter(|(path, _)| asked(path)) {
            let file = match disk.filter(|_| of == OfIndex::Old) {
                Some(disk) => self.file_in_conflict(&path, any, disk)?,
                None => None,
            };
            let against = |side: Option<WorkEntry>| side.filter(|_| of == OfIndex::Old);
            let at = path.to_path().map(|path| self.root.join(path));
            let directory = at.is_ok_and(|at| at.symlink_metadata().is_ok_and(|m| m.is_dir()));
            conflicts.push(Conflict {
                ours: against(ours),
                theirs: against(theirs),
                file,
                directory: directory && of == OfIndex::Old && disk.is_some(),
                path,
            });
        }
        Ok(conflicts)
    }

    /// The file at `path`, where one is there, with the mode it has and
    /// named by what it would be stored as; `staged` is an entry the
    /// index has for the path.
    fn file_in_conflict(
        &self,
        path: &BString,
        staged: ObjectId,
        disk: &Worktree,
    ) -> Res<Option<WorkEntry>> {
        let Ok(at) = path.to_path().map(|path| self.root.join(path)) else {
            return Ok(None);
        };
        let Some(meta) = at.symlink_metadata().ok().filter(|meta| !meta.is_dir()) else {
            return Ok(None);
        };
        let mut file = WorkEntry {
            path: path.clone(),
            oid: staged,
            mode: alt_worktree::FileStat::of(&meta).git_mode(),
        };
        let stored = self.worktree_bytes(&file, disk)?;
        file.oid = ObjectId::hash_object(self.store.algo()?, ObjectKind::Blob, &stored);
        Ok(Some(file))
    }

    /// The changes as the patch shows them. Where the new side can add a
    /// file (`cached`: any diff but index to working tree), a removed file
    /// and an added file that are one file renamed become one entry,
    /// reported at the new path, as in git.
    pub(super) fn pairs<'c>(
        &self,
        changes: &'c [alt_worktree::Change<'c>],
        cached: bool,
    ) -> Res<Vec<Pair<'c>>> {
        if !cached {
            return Ok(changes.iter().map(plain).collect());
        }
        use alt_diff::rename::File;
        let (removed, added) = (of_one_side(changes, true), of_one_side(changes, false));
        let file = |ch: &&'c alt_worktree::Change<'c>| {
            let w = ch.old.or(ch.new).expect("one side exists");
            File {
                path: ch.path.as_slice(),
                id: w.oid.as_bytes(),
                mode: w.mode,
            }
        };
        let sources: Vec<File<'_>> = removed.iter().map(file).collect();
        let targets: Vec<File<'_>> = added.iter().map(file).collect();
        let mut load = |source: bool, i: usize| -> Res<Vec<u8>> {
            let ch = if source { removed[i] } else { added[i] };
            self.blob_bytes(ch.old.or(ch.new).expect("one side exists").oid)
        };
        let renames = alt_diff::rename::detect(&sources, &targets, &mut load)?;
        let mut pairs = Vec::with_capacity(changes.len());
        for ch in changes {
            if renames.iter().any(|r| std::ptr::eq(removed[r.src], ch)) {
                continue;
            }
            let from = renames.iter().find(|r| std::ptr::eq(added[r.dst], ch));
            pairs.push(match from {
                Some(r) => Pair {
                    old_path: removed[r.src].path,
                    old: removed[r.src].old,
                    similarity: Some(r.percent()),
                    ..plain(ch)
                },
                None => plain(ch),
            });
        }
        Ok(pairs)
    }

    /// What the diff of `changes` lists, by path: a path in conflict
    /// before the change of its file, and of the changes those `filter`
    /// keeps.
    pub(super) fn listed<'c>(
        &self,
        changes: &'c [alt_worktree::Change<'c>],
        conflicts: &'c [Conflict],
        cached: bool,
        (filter, twice): (Option<&str>, bool),
    ) -> Res<Vec<Listed<'c>>> {
        let filter = Filter::of(filter.unwrap_or_default(), twice)?;
        let in_conflict = |path: &BString| conflicts.iter().any(|c| c.path == *path);
        let mut listed = Vec::new();
        for conflict in conflicts {
            listed.push(Listed::Unmerged(conflict));
            let Some(ours) = &conflict.ours else {
                continue;
            };
            let pair = Pair {
                old_path: &conflict.path,
                new_path: &conflict.path,
                old: Some(ours),
                new: conflict.file.as_ref(),
                similarity: None,
            };
            // a file that reads as our side is no change of it
            let same = |file: &WorkEntry| file.oid == ours.oid && file.mode == ours.mode;
            if !conflict.file.as_ref().is_some_and(same) {
                listed.push(Listed::Ours(pair, conflict));
            }
        }
        for pair in self.pairs(changes, cached)? {
            if !in_conflict(pair.new_path) && !in_conflict(pair.old_path) {
                listed.push(Listed::Changed(pair));
            }
        }
        let letters: Vec<String> = listed.iter().map(Listed::letter).collect();
        let letters: Vec<&str> = letters.iter().map(|letter| &letter[..1]).collect();
        let mut keeps = filter.keeps(&letters).into_iter();
        listed.retain(|_| keeps.next().expect("one of each"));
        // stable: a path in conflict stays before the change of its file
        listed.sort_by(|a, b| a.path().cmp(b.path()));
        Ok(listed)
    }
}
