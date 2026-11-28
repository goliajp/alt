//! The files a commit changes, as `--name-only` and `--name-status` list
//! them after it.

use std::collections::BTreeMap;

use alt_bytes::BString;
use alt_git_codec::{Commit, ObjectId};
use alt_repo::Repository;

use crate::tree_changes::{self, FileDiff};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// What follows a commit in place of its patch.
#[derive(Default)]
pub(crate) struct Names {
    pub(crate) lines: Vec<u8>,
    /// whether the commit has such a part at all: a merge has none in a
    /// log, and one that may be empty when it is shown by itself
    pub(crate) part: bool,
}

fn commit(repo: &Repository, oid: &ObjectId) -> Res<Commit> {
    let object = repo.read_object(oid)?;
    let object = object.ok_or_else(|| format!("commit {oid} missing"))?;
    Ok(Commit::parse(&object.data)?)
}

/// The letter git has for how `file` changed.
fn letter(file: &FileDiff) -> String {
    let kind = |mode: u32| mode & 0o170000;
    match (&file.old, &file.new, file.similarity) {
        (_, _, Some(percent)) => format!("R{percent:03}"),
        (None, _, _) => "A".to_owned(),
        (_, None, _) => "D".to_owned(),
        (Some(old), Some(new), _) if kind(old.mode) != kind(new.mode) => "T".to_owned(),
        _ => "M".to_owned(),
    }
}

/// What is listed for a merge.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Merges {
    Nothing,
    /// what it has unlike every one of its parents
    UnlikeAll,
    /// what it changes from its first parent, as for any other commit
    FromFirst,
}

/// The files `oid` changes from its parent, a root commit from nothing.
pub(crate) fn of(repo: &Repository, oid: &ObjectId, status: bool, merges: Merges) -> Res<Names> {
    let parsed = commit(repo, oid)?;
    let mut parents: Vec<ObjectId> = parsed.parents().collect();
    if parents.len() > 1 && merges == Merges::Nothing {
        return Ok(Names::default());
    }
    if merges == Merges::FromFirst {
        parents.truncate(1);
    }
    let quotepath = crate::git_settings::repository(repo)?
        .get_bool("core", None, "quotepath")
        .transpose()?
        .unwrap_or(true);
    let mut lines = Vec::new();
    let mut line = |letters: &str, paths: &[&BString]| -> Res<()> {
        if status {
            lines.extend_from_slice(letters.as_bytes());
            lines.push(b'\t');
        }
        for (at, path) in paths.iter().enumerate() {
            if at > 0 {
                lines.push(b'\t');
            }
            crate::quote::write_path(&mut lines, path, quotepath)?;
        }
        lines.push(b'\n');
        Ok(())
    };
    let against = |parent: Option<&ObjectId>| -> Res<Vec<FileDiff>> {
        let old = match parent {
            Some(parent) => commit(repo, parent)?.tree(),
            None => None,
        };
        let changes = tree_changes::changes(repo, old, parsed.tree())?;
        tree_changes::pair_renames(repo, changes)
    };
    if parents.len() < 2 {
        for file in against(parents.first())? {
            match (&file.old_path, status) {
                (Some(old), true) => line(&letter(&file), &[old, &file.path])?,
                _ => line(&letter(&file), &[&file.path])?,
            }
        }
        return Ok(Names { lines, part: true });
    }
    // a path every parent has otherwise, with a letter for each of them
    let mut unlike_all: BTreeMap<BString, String> = BTreeMap::new();
    for (at, parent) in parents.iter().enumerate() {
        let mut here = BTreeMap::new();
        for file in against(Some(parent))? {
            let letters = unlike_all.get(&file.path).cloned().unwrap_or_default();
            if at == 0 || unlike_all.contains_key(&file.path) {
                here.insert(file.path.clone(), letters + &letter(&file)[..1]);
            }
        }
        unlike_all = here;
    }
    for (path, letters) in &unlike_all {
        line(letters, &[path])?;
    }
    Ok(Names { lines, part: true })
}
