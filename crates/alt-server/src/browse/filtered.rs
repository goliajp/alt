//! First-parent history, of the commits that changed a path or are by an author.
use super::history::{CommitSummary, Sought, summary};
use super::reader::{self, Stored};
use super::signed::{self, Line, Signer};
use super::trees::Trees;
use super::{READ, Reader, STRUCTURED, path_bytes};
use crate::git_packs::{id, raw};
use alt_git_codec::ObjectId;
use alt_server_store::{Credential, Error, PackView, Page, Result, Store};
use std::sync::atomic::AtomicBool;

/// The work one answer does, a commit a step and the trees looked into for it
/// as many as that takes: about what two thousand commits of a path one
/// directory down take. A page that did not fill by then says where the next
/// begins all the same, and may hold no commit at all.
pub(super) const STEPS: u64 = 8000;
/// the commits one answer reads to ask whose they are
pub(super) const READS: usize = 400;

/// whether `author`, as a page shows it, is who was asked for: an account by
/// its id or its login name, or whoever is shown with that address
fn by(author: &Signer, asked: &str) -> bool {
    let account = author.account.as_ref();
    account.is_some_and(|account| account.id == asked)
        || account.is_some_and(|account| account.login_name.as_deref() == Some(asked))
        || (author.email.as_deref()).is_some_and(|email| email.eq_ignore_ascii_case(asked))
}

/// a commit read for a page, and its two lines to be asked whose they are
type Read = (CommitSummary, [Line; 2]);

struct Scan<'a, 'r> {
    reader: &'a mut Reader<'r>,
    trees: Trees,
    path: &'a [u8],
}
impl Scan<'_, '_> {
    /// The commit `commit` read where it changed the path, with its first
    /// parent: it has there what that parent has not.
    fn look(&mut self, commit: ObjectId) -> Result<(Option<Read>, Option<ObjectId>)> {
        self.reader.spend(1)?;
        let info = self.reader.known(&raw(commit))?;
        let first = info.parents.first().map(id);
        if !self.path.is_empty() {
            let here = self.trees.at(self.reader, id(&info.tree), self.path)?;
            let below = match info.parents.first() {
                Some(first) => {
                    let tree = self.reader.known(first)?.tree;
                    self.trees.at(self.reader, id(&tree), self.path)?
                }
                None => None,
            };
            if here == below {
                return Ok((None, first));
            }
        }
        let (oid, commit) = self.reader.commit(commit)?;
        Ok((Some(summary(oid, &commit)), first))
    }
}

/// The commits below `start` that changed `path`, read until `most` are, the
/// work of an answer is done or what is written of them is past what a page
/// is written in; and the commit the next answer begins at.
pub(super) fn scanned(
    reader: &mut Reader,
    start: ObjectId,
    path: &[u8],
    most: usize,
) -> Result<(Vec<Read>, Option<ObjectId>)> {
    // a tag is followed to its commit; the commits below are known by their ids
    let mut pending = Some(reader.commit(start)?.0);
    let mut scan = Scan {
        reader,
        trees: Trees::default(),
        path,
    };
    let (mut read, mut written, mut looked) = (Vec::new(), 0, false);
    while let Some(commit) = pending.filter(|_| read.len() < most) {
        let (found, first) = match scan.look(commit) {
            // the work of an answer is done: the next begins at this commit
            Err(Error::Limit(READ | reader::STEPS)) if looked => break,
            other => other?,
        };
        looked = true;
        if let Some(found) = found {
            written += alt_json::to_vec(&found.0)?.len();
            if written > STRUCTURED && !read.is_empty() {
                break;
            }
            read.push(found);
        }
        pending = first;
    }
    Ok((read, pending))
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
    let most = if sought.author.is_empty() {
        limit
    } else {
        READS
    };
    let (read, pending) = {
        let stored = Stored(store, view);
        let mut reader = Reader::new(&stored, gone).within_steps(STEPS);
        scanned(&mut reader, start, &path, most)?
    };
    // whose the commits are is asked once, for all that were read
    let (mut items, mut lines) = (Vec::new(), Vec::new());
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
