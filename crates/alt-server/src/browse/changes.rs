//! What a commit changed: the files that differ from its first parent, a page
//! of them at a time, each with what changed in it.
use super::changed::{self, File, Listed};
use super::treediff::Side;
use super::{READ, Reader, display, hex, path_bytes, reached, reader::Objects, reader::Stored};
use crate::compared::{self, Compared};
use alt_git_codec::ObjectId;
use alt_server_store::{Credential, Error, Result, Store};
use std::sync::atomic::AtomicBool;

/// the files of one page
const FILES: usize = 100;
/// a version of a file past this size is not compared
pub(super) const COMPARED: u64 = 1024 * 1024;
/// the lines of the hunks of one file in one answer, and what they are written in
const HUNKS: (usize, usize) = (2000, 256 * 1024);
/// what the files of one page are written in
const PAGE: usize = 2 * 1024 * 1024;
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
    /// Some files that changed are not among those: there are more than are
    /// found, their paths are longer than are found, or more of the trees
    /// would have to be read than an answer reads.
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
    /// Why nothing is told of what changed inside: `identical` where the mode
    /// alone changed, `link` for a link to another repository, `binary` for
    /// what is no text, `size` for a version past what is compared, `lines`
    /// for versions of more lines than are compared, `unasked` on a page
    /// asked for without.
    pub(super) uncompared: Option<&'static str>,
    pub(super) compared: Option<Compared>,
}

/// What of the files a commit changed one answer tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// a page of the files, each with what changed in it
    Compared,
    /// a page of the files and nothing of what changed in them: no file is opened
    Brief,
    /// the file of this path alone, by its hexadecimal digits
    File(String),
}

fn link(side: &Option<Side>) -> bool {
    side.is_some_and(|side| side.mode & 0o170000 == LINK)
}

/// What changed inside `file`, or why that is not told: the lines of its hunks
/// from the one after the first `given` on.
fn inside(
    reader: &mut Reader,
    file: &File,
    sizes: (Option<u64>, Option<u64>),
    (given, work): (usize, &mut u64),
) -> Result<(Option<&'static str>, Option<Compared>)> {
    let ids = (
        file.before.map(|side| side.oid),
        file.after.map(|side| side.oid),
    );
    if link(&file.before) || link(&file.after) {
        return Ok((Some("link"), None));
    }
    if ids.0 == ids.1 {
        return Ok((Some("identical"), None));
    }
    if sizes.0.max(sizes.1) > Some(COMPARED) {
        // a version too large to compare is told to be no text where its
        // beginning says so, and where its beginning is read for that
        for oid in [ids.0, ids.1].into_iter().flatten() {
            let beginning = reader.beginning(oid, BEGINNING)?;
            if beginning.is_some_and(|beginning| compared::binary(&beginning)) {
                return Ok((Some("binary"), None));
            }
        }
        return Ok((Some("size"), None));
    }
    let mut read = |oid: Option<ObjectId>| match oid {
        Some(oid) => {
            let read = reader.within(oid, COMPARED)?.ok_or(Error::Limit(READ));
            read.map(|(_, bytes)| Some(bytes))
        }
        None => Ok(None),
    };
    let (before, after) = (read(ids.0)?, read(ids.1)?);
    // versions of more lines than one answer compares are not compared; ones
    // there is no work left for on this page begin the next
    let takes = compared::lines(before.as_deref(), after.as_deref());
    if takes > compared::LINES {
        return Ok((Some("lines"), None));
    }
    *work = work.checked_sub(takes).ok_or(Error::Limit(READ))?;
    match compared::compare(before.as_deref(), after.as_deref(), given, HUNKS)? {
        Some(compared) => Ok((None, Some(compared))),
        None => Ok((Some("binary"), None)),
    }
}

/// `file` as a page tells it, the lines of its hunks from the one after the
/// first `given` on; nothing of what changed in it where no work is given.
fn told(reader: &mut Reader, file: &File, given: Option<(usize, &mut u64)>) -> Result<FileChange> {
    let sized = |side: &Option<Side>| match side {
        Some(side) if side.mode & 0o170000 != LINK => reader.sized(side.oid).map(|v| Some(v.1)),
        _ => Ok(None),
    };
    let (before_bytes, after_bytes) = (sized(&file.before)?, sized(&file.after)?);
    let (uncompared, compared) = match given {
        Some(given) => inside(reader, file, (before_bytes, after_bytes), given)?,
        None => (Some("unasked"), None),
    };
    let previous = file.previous.as_ref();
    Ok(FileChange {
        path: hex(&file.path),
        display_path: display(&file.path),
        previous_path: previous.map(|(path, _)| hex(path)),
        previous_display_path: previous.map(|(path, _)| display(path)),
        kind: match previous {
            Some(_) => "renamed",
            None => compared::kind(file.before.is_some(), file.after.is_some()),
        },
        similarity: previous.map(|(_, percent)| *percent),
        before: file.before.map(|side| side.oid.to_string()),
        after: file.after.map(|side| side.oid.to_string()),
        before_mode: file.before.map(|side| side.mode),
        after_mode: file.after.map(|side| side.mode),
        before_bytes,
        after_bytes,
        uncompared,
        compared,
    })
}

/// The files of `listed` from the one after the first `after` on, as many as a
/// page holds and is written in, and where the next page begins.
fn page(
    reader: &mut Reader,
    listed: &Listed,
    (after, brief): (usize, bool),
) -> Result<(Vec<FileChange>, Option<usize>)> {
    if after > listed.files.len() {
        return Err(Error::Precondition("changes page"));
    }
    // the brackets around the files, and for each the comma after it
    let (mut changes, mut written, mut work) = (Vec::new(), 2, compared::ANSWER_LINES);
    for (index, file) in listed.files.iter().enumerate().skip(after) {
        if changes.len() == FILES {
            return Ok((changes, Some(index)));
        }
        // the first file of a page has all the work of an answer
        let mut left = if changes.is_empty() {
            compared::ANSWER_LINES
        } else {
            work
        };
        let change = match told(reader, file, (!brief).then_some((0, &mut left))) {
            // what a page may read is used up: this file begins the next
            Err(Error::Limit(READ)) if !changes.is_empty() => return Ok((changes, Some(index))),
            other => other?,
        };
        work = left;
        written += alt_json::to_vec(&change)?.len() + 1;
        if written > PAGE && !changes.is_empty() {
            return Ok((changes, Some(index)));
        }
        changes.push(change);
    }
    Ok((changes, None))
}

/// [`changes`] of the objects of a view the commit was found led to in.
pub(super) fn of(
    (objects, within): (&dyn Objects, &str),
    (asked, gone): (ObjectId, Option<&AtomicBool>),
    asked_for: (Option<&[u8]>, bool),
    after: usize,
) -> Result<ChangesPage> {
    let (only, brief) = asked_for;
    let listed = changed::listed((objects, within), (asked, gone))?;
    // what is read to compare the files of the page is within what an answer
    // may read by itself
    let mut reader = Reader::new(objects, gone);
    let (changes, next) = match only {
        Some(only) => {
            let file = (listed.files.iter().find(|file| file.path == only))
                .ok_or(Error::Precondition("tree path absent"))?;
            (
                vec![told(
                    &mut reader,
                    file,
                    Some((after, &mut compared::ANSWER_LINES.clone())),
                )?],
                None,
            )
        }
        None => page(&mut reader, &listed, (after, brief))?,
    };
    Ok(ChangesPage {
        commit: listed.commit.to_string(),
        parent: listed.parent.map(|parent| parent.to_string()),
        files: listed.files.len(),
        files_truncated: listed.left_out,
        similar_renames: listed.similar,
        changes,
        next: next.map(|index| index.to_string()),
    })
}

/// What the commit `asked` changed from its first parent, or from nothing where
/// it has none: a page of the files from the one after the first `after` on,
/// with what changed in each or without, or one file by its path with the
/// lines of its hunks from the one after the first `after` on.
pub fn changes(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (asked, gone): (ObjectId, Option<&AtomicBool>),
    told: &Told,
    after: usize,
) -> Result<ChangesPage> {
    let only = match told {
        Told::File(path) => Some(path_bytes(path)?),
        _ => None,
    };
    let view = reached::led_to(store, credential, repository, (asked, gone))?;
    // what a commit changed is kept by the repository of this store it is in
    let within = store.pack_directory_name(repository);
    let stored = (
        &Stored(store, &view) as &dyn Objects,
        &*within.to_string_lossy(),
    );
    of(
        stored,
        (asked, gone),
        (only.as_deref(), *told == Told::Brief),
        after,
    )
}
