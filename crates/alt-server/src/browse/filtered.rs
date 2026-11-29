//! First-parent history, of the commits that changed a path or are by an author.
use super::history::{CommitSummary, Sought, summary};
use super::signed::{self, Line, Signer};
use super::trees::Trees;
use super::{READ, Reader, STRUCTURED, path_bytes};
use crate::git_packs::{id, raw};
use alt_git_codec::ObjectId;
use alt_server_store::{Credential, Error, PackView, Page, Result, Store};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The commits one answer goes through. A page that did not fill by then says
/// where the next begins all the same, and may hold no commit at all.
const STEPS: usize = 2000;
/// the commits one answer reads to ask whose they are
const READS: usize = 400;

/// whether `author`, as a page shows it, is who was asked for: an account by
/// its id or its login name, or whoever is shown with that address
fn by(author: &Signer, asked: &str) -> bool {
    let account = author.account.as_ref();
    account.is_some_and(|account| account.id == asked)
        || account.is_some_and(|account| account.login_name.as_deref() == Some(asked))
        || (author.email.as_deref()).is_some_and(|email| email.eq_ignore_ascii_case(asked))
}

/// The page of the history below `start` that `sought` asks for. A commit
/// changed a path where it has there what its first parent has not, as the
/// page of the commit compares it. Whose a commit is goes by what a page shows
/// of its author to the one who asks, and by nothing else of the object.
pub(super) fn page(
    store: &mut Store,
    credential: &Credential,
    view: &PackView,
    (start, gone): (ObjectId, Option<&AtomicBool>),
    sought: &Sought,
    limit: usize,
) -> Result<Page<CommitSummary>> {
    let path = path_bytes(&sought.path)?;
    let mut reader = Reader::new(store, view);
    let known = |oid: &ObjectId| {
        let known = view.segments.commit(&raw(*oid));
        known.ok_or(Error::Integrity("commit of a history"))
    };
    // a tag is followed to its commit; the commits below are known by their ids
    let mut pending = Some(reader.commit(start)?.0);
    let mut trees = Trees::default();
    let mut read: Vec<(CommitSummary, [Line; 2])> = Vec::new();
    let mut written = 0;
    for step in 0..STEPS {
        let Some(commit) = pending else {
            break;
        };
        let most = if sought.author.is_empty() {
            limit
        } else {
            READS
        };
        if read.len() == most {
            break;
        }
        if gone.is_some_and(|gone| gone.load(Relaxed)) {
            return Err(Error::Busy("the request is waited for no longer"));
        }
        let info = known(&commit)?;
        let first = info.parents.first().map(id);
        let mut look = || -> Result<Option<(CommitSummary, [Line; 2])>> {
            if !path.is_empty() {
                let here = trees.at(&mut reader, id(&info.tree), &path)?;
                let below = match first {
                    Some(first) => trees.at(&mut reader, id(&known(&first)?.tree), &path)?,
                    None => None,
                };
                if here == below {
                    return Ok(None);
                }
            }
            let (oid, commit) = reader.commit(commit)?;
            Ok(Some(summary(oid, &commit)))
        };
        let found = match look() {
            // what an answer may read is used up: the next begins at this commit
            Err(Error::Limit(READ)) if step > 0 => break,
            other => other?,
        };
        if let Some(found) = found {
            written += alt_json::to_vec(&found.0)?.len();
            if written > STRUCTURED && !read.is_empty() {
                break;
            }
            read.push(found);
        }
        pending = first;
    }
    // whose the commits are is asked once, for all that were read
    let mut items = Vec::new();
    let mut lines = Vec::new();
    for (item, [author, committer]) in read {
        items.push(item);
        lines.extend([author, committer]);
    }
    let mut shown = signed::shown(store, credential, lines)?.into_iter();
    let mut page = Page {
        items: Vec::new(),
        next: pending.map(|commit| commit.to_string()),
    };
    for mut item in items {
        let (Some(author), Some(committer)) = (shown.next(), shown.next()) else {
            break;
        };
        (item.author, item.committer) = (author, committer);
        if !sought.author.is_empty() && !by(&item.author, &sought.author) {
            continue;
        }
        if page.items.len() == limit {
            // the page is full: the next begins at the first commit left out
            page.next = Some(item.oid);
            break;
        }
        page.items.push(item);
    }
    Ok(page)
}
