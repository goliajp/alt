//! What a commit changed: the files that differ from its first parent, a page
//! of them at a time, each with what changed in it.
use super::treediff::{self, Changed, Side};
use super::{READ, Reader, display, hex, path_bytes, reached};
use crate::compared::{self, Compared};
use alt_diff::rename;
use alt_git_codec::ObjectId;
use alt_server_store::{Credential, Error, Result, Store};

/// the files of one page
const FILES: usize = 100;
/// the files a commit is found to have changed; one that changed more is told so
const MOST: usize = 50_000;
/// a version of a file past this size is not compared
const COMPARED: u64 = 1024 * 1024;
/// the lines of the hunks of one file in one answer, and what they are written in
const HUNKS: (usize, usize) = (2000, 256 * 1024);
/// what the files of one page are written in
const PAGE: usize = 2 * 1024 * 1024;
/// The removed files times the added ones that are searched for a file that
/// was renamed and changed; past it, as past what an answer may read, a file is
/// renamed only where its content is the same.
const PAIRS: usize = 40_000;
/// what tells that a version is no text is in its first bytes
const BEGINNING: u64 = 8000;
const LINK: u32 = 0o160000;

#[derive(alt_json::ToJson)]
pub struct ChangesPage {
    pub(super) commit: String,
    /// what the commit is compared with: its first parent, or nothing
    pub(super) parent: Option<String>,
    /// how many files changed, up to as many as are found
    pub(super) files: usize,
    pub(super) files_truncated: bool,
    /// every removed file was compared with every added one for a rename
    pub(super) similar_renames: bool,
    pub(super) changes: Vec<FileChange>,
    /// where the page after this one begins, when this is not the last
    pub(super) next: Option<String>,
}
#[derive(alt_json::ToJson)]
pub(super) struct FileChange {
    pub(super) path: String,
    pub(super) display_path: String,
    /// of a renamed file: where it was
    pub(super) previous_path: Option<String>,
    pub(super) previous_display_path: Option<String>,
    pub(super) kind: &'static str,
    /// of a renamed file: how much of it stayed, in hundredths
    pub(super) similarity: Option<u32>,
    pub(super) before: Option<String>,
    pub(super) after: Option<String>,
    pub(super) before_mode: Option<u32>,
    pub(super) after_mode: Option<u32>,
    pub(super) before_bytes: Option<u64>,
    pub(super) after_bytes: Option<u64>,
    /// why nothing is told of what changed inside: `identical`, `link` or `size`
    pub(super) uncompared: Option<&'static str>,
    pub(super) compared: Option<Compared>,
}
struct File {
    path: Vec<u8>,
    previous: Option<(Vec<u8>, u32)>,
    before: Option<Side>,
    after: Option<Side>,
}

/// `found` with each removed file that an added one was renamed from put
/// beside it, and whether every pair that could be one was compared.
fn paired(reader: &mut Reader, found: Vec<Changed>) -> Result<(Vec<File>, bool)> {
    // where each removed file and each added one is in `found`, and its one version
    let one = |removed: bool| -> Vec<(usize, Side)> {
        let version = |(at, file): (usize, &Changed)| match (file.before, file.after) {
            (Some(side), None) if removed => Some((at, side)),
            (None, Some(side)) if !removed => Some((at, side)),
            _ => None,
        };
        found.iter().enumerate().filter_map(version).collect()
    };
    let (removed, added) = (one(true), one(false));
    fn files<'a>(found: &'a [Changed], of: &'a [(usize, Side)]) -> Vec<rename::File<'a>> {
        let file = |(at, side): &'a (usize, Side)| rename::File {
            path: &found[*at].path,
            id: side.oid.as_bytes(),
            mode: side.mode,
        };
        of.iter().map(file).collect()
    }
    let (sources, targets) = (files(&found, &removed), files(&found, &added));
    let all = removed.len().saturating_mul(added.len()) <= PAIRS;
    let mut searched = all;
    let mut load = |from: bool, at: usize| -> Result<Vec<u8>> {
        // a file that is not read is like no other, and is renamed only where
        // another has its very content
        if !all {
            return Ok(Vec::new());
        }
        let side = if from { removed[at].1 } else { added[at].1 };
        match reader.within(side.oid, COMPARED) {
            Ok(Some((_, bytes))) => Ok(bytes),
            Ok(None) | Err(Error::Limit(READ)) => {
                searched = false;
                Ok(Vec::new())
            }
            Err(error) => Err(error),
        }
    };
    let renames = rename::detect(&sources, &targets, &mut load)?;
    let mut from = vec![None; found.len()];
    let mut gone = vec![false; found.len()];
    for renamed in &renames {
        from[added[renamed.dst].0] = Some((removed[renamed.src].0, renamed.percent()));
        gone[removed[renamed.src].0] = true;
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
    Ok((files, searched))
}

/// `file` as a page tells it, the lines of its hunks from the one after the
/// first `given` on.
fn told(reader: &mut Reader, file: &File, given: usize) -> Result<FileChange> {
    let link = |side: &Option<Side>| side.is_some_and(|side| side.mode & 0o170000 == LINK);
    let sized = |side: &Option<Side>| match side {
        Some(side) if side.mode & 0o170000 != LINK => reader.sized(side.oid).map(|v| Some(v.1)),
        _ => Ok(None),
    };
    let (before_bytes, after_bytes) = (sized(&file.before)?, sized(&file.after)?);
    let ids = (
        file.before.map(|side| side.oid),
        file.after.map(|side| side.oid),
    );
    let (uncompared, compared) = if link(&file.before) || link(&file.after) {
        (Some("link"), None)
    } else if ids.0 == ids.1 {
        (Some("identical"), None)
    } else if before_bytes.max(after_bytes) > Some(COMPARED) {
        let mut binary = false;
        for oid in [ids.0, ids.1].into_iter().flatten() {
            binary |= alt_diff::is_binary(&reader.beginning(oid, BEGINNING)?);
        }
        match binary {
            true => (None, Some(Compared::binary())),
            false => (Some("size"), None),
        }
    } else {
        let mut read = |oid: Option<ObjectId>| match oid {
            Some(oid) => {
                (reader.within(oid, COMPARED)?.ok_or(Error::Limit(READ))).map(|v| Some(v.1))
            }
            None => Ok(None),
        };
        let (before, after) = (read(ids.0)?, read(ids.1)?);
        let compared = compared::compare(before.as_deref(), after.as_deref(), given, HUNKS)?;
        (None, Some(compared))
    };
    Ok(FileChange {
        path: hex(&file.path),
        display_path: display(&file.path),
        previous_path: file.previous.as_ref().map(|(path, _)| hex(path)),
        previous_display_path: file.previous.as_ref().map(|(path, _)| display(path)),
        kind: match file.previous {
            Some(_) => "renamed",
            None => compared::kind(file.before.is_some(), file.after.is_some()),
        },
        similarity: file.previous.as_ref().map(|(_, percent)| *percent),
        before: ids.0.map(|oid| oid.to_string()),
        after: ids.1.map(|oid| oid.to_string()),
        before_mode: file.before.map(|side| side.mode),
        after_mode: file.after.map(|side| side.mode),
        before_bytes,
        after_bytes,
        uncompared,
        compared,
    })
}

/// What the commit `asked` changed from its first parent, or from nothing where
/// it has none: a page of the files from the one after the first `after` on,
/// or, where `only` names a file by its path, that file with the lines of its
/// hunks from the one after the first `after` on.
pub fn changes(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (asked, gone): (ObjectId, Option<&std::sync::atomic::AtomicBool>),
    only: Option<&str>,
    after: usize,
) -> Result<ChangesPage> {
    let only = only.map(path_bytes).transpose()?;
    let view = reached::led_to(store, credential, repository, (asked, gone))?;
    let mut reader = Reader::new(store, &view);
    let (oid, commit) = reader.commit(asked)?;
    let tree =
        |commit: &alt_git_codec::Commit| commit.tree().ok_or(Error::Integrity("commit tree"));
    let parent = commit.parents().next();
    let below = match parent {
        Some(parent) => Some(tree(&reader.commit(parent)?.1)?),
        None => None,
    };
    let (found, files_truncated) =
        treediff::between(&mut reader, below, Some(tree(&commit)?), MOST)?;
    // what is read to find renames, and what is read to compare the files of
    // the page, are each within what an answer may read
    let (files, similar_renames) = paired(&mut Reader::new(store, &view), found)?;
    let mut reader = Reader::new(store, &view);
    let (mut changes, mut next) = (Vec::new(), None);
    if let Some(only) = only {
        let file = (files.iter().find(|file| file.path == only))
            .ok_or(Error::Precondition("tree path absent"))?;
        changes.push(told(&mut reader, file, after)?);
    } else {
        if after > files.len() {
            return Err(Error::Precondition("changes page"));
        }
        // the brackets around the files, and for each the comma after it
        let mut written = 2;
        for (index, file) in files.iter().enumerate().skip(after) {
            if changes.len() == FILES {
                next = Some(index);
                break;
            }
            let change = match told(&mut reader, file, 0) {
                // what a page may read is used up: this file begins the next
                Err(Error::Limit(READ)) if !changes.is_empty() => {
                    next = Some(index);
                    break;
                }
                other => other?,
            };
            written += alt_json::to_vec(&change)?.len() + 1;
            if written > PAGE && !changes.is_empty() {
                next = Some(index);
                break;
            }
            changes.push(change);
        }
    }
    Ok(ChangesPage {
        commit: oid.to_string(),
        parent: parent.map(|parent| parent.to_string()),
        files: files.len(),
        files_truncated,
        similar_renames,
        changes,
        next: next.map(|index| index.to_string()),
    })
}
