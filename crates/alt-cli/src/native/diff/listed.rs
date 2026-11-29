//! What a diff lists: the files that changed, those `--diff-filter`
//! keeps of them, and the paths in conflict where a side is the index.

use std::collections::BTreeMap;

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
    path: BString,
    /// against the files, where our side has the path and its file is
    /// there: our entry, which the file is shown as a change of
    ours: Option<WorkEntry>,
}

/// One entry of what a diff lists.
pub(super) enum Listed<'a> {
    /// a path in conflict
    Unmerged(&'a BString),
    /// the file of a path in conflict against our side of it
    Ours(Pair<'a>),
    Changed(Pair<'a>),
}

impl Listed<'_> {
    fn path(&self) -> &BString {
        match self {
            Listed::Unmerged(path) => path,
            Listed::Ours(pair) | Listed::Changed(pair) => pair.new_path,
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

/// Whether `--diff-filter=<filter>` keeps a file with the status
/// `letter`: one of the capital letters it names where it names any,
/// and none of the small ones.
fn kept(filter: &str, letter: &str) -> bool {
    let small = letter.to_ascii_lowercase();
    let named = filter.chars().any(|c| c.is_ascii_uppercase());
    !filter.contains(&small) && (!named || filter.contains(letter))
}

impl NativeRepo<'_> {
    /// The paths in conflict among those `asked` for, where the diff has
    /// the index for a side.
    pub(super) fn conflicts(
        &self,
        of: OfIndex,
        asked: &dyn Fn(&BString) -> bool,
    ) -> Res<Vec<Conflict>> {
        if of == OfIndex::No {
            return Ok(Vec::new());
        }
        let mut found: BTreeMap<BString, Option<WorkEntry>> = BTreeMap::new();
        let index = self.index()?;
        for entry in index.entries.iter().filter(|entry| entry.stage() != 0) {
            let ours = found.entry(entry.path.clone()).or_default();
            if entry.stage() == 2 {
                *ours = Some(WorkEntry {
                    path: entry.path.clone(),
                    oid: entry.oid,
                    mode: entry.mode,
                });
            }
        }
        let there = |path: &BString| {
            let file = path.to_path().map(|path| self.root.join(path));
            file.is_ok_and(|file| file.symlink_metadata().is_ok())
        };
        let found = found.into_iter().filter(|(path, _)| asked(path));
        let conflicts = found.map(|(path, ours)| Conflict {
            ours: ours.filter(|_| of == OfIndex::Old && there(&path)),
            path,
        });
        Ok(conflicts.collect())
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
        filter: Option<&str>,
    ) -> Res<Vec<Listed<'c>>> {
        let keep = |letter: &str| filter.is_none_or(|filter| kept(filter, letter));
        let in_conflict = |path: &BString| conflicts.iter().any(|c| c.path == *path);
        let mut listed = Vec::new();
        for conflict in conflicts {
            if keep("U") {
                listed.push(Listed::Unmerged(&conflict.path));
            }
            if let Some(ours) = conflict.ours.as_ref().filter(|_| keep("M")) {
                listed.push(Listed::Ours(Pair {
                    old_path: &conflict.path,
                    new_path: &conflict.path,
                    old: Some(ours),
                    new: Some(ours),
                    similarity: None,
                }));
            }
        }
        for pair in self.pairs(changes, cached)? {
            let conflicted = in_conflict(pair.new_path) || in_conflict(pair.old_path);
            if !conflicted && keep(&letter(&pair)[..1]) {
                listed.push(Listed::Changed(pair));
            }
        }
        // stable: a path in conflict stays before the change of its file
        listed.sort_by(|a, b| a.path().cmp(b.path()));
        Ok(listed)
    }
}
