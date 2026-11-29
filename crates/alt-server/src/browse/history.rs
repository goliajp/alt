//! First-parent history, a page at a time.
use super::reader::Stored;
use super::signed::{self, Line, Signer};
use super::{READ, Reader, STRUCTURED};
use alt_git_codec::{Commit, ObjectId};
use alt_server_store::{Credential, Error, Page, Result, Store};

#[derive(alt_json::ToJson)]
pub struct CommitSummary {
    pub(super) oid: String,
    pub(super) parents: Vec<String>,
    pub(super) author: Signer,
    pub(super) committer: Signer,
    pub(super) timestamp: String,
    pub(super) message: String,
}
/// one commit, as its own page shows it
#[derive(alt_json::ToJson)]
pub struct CommitDetail {
    oid: String,
    tree: String,
    parents: Vec<String>,
    author: Signer,
    committer: Signer,
    message: String,
}
/// The commit `asked`, or the one a tag of that id leads to, where a ref the
/// caller reads leads to it.
pub fn commit(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (asked, gone): (ObjectId, Option<&std::sync::atomic::AtomicBool>),
) -> Result<CommitDetail> {
    let view = super::reached::led_to(store, credential, repository, (asked, gone))?;
    let (oid, commit) = {
        let stored = Stored(store, &view);
        Reader::new(&stored, gone).commit(asked)?
    };
    let lines = signed::lines(&commit).into();
    let mut shown = signed::shown(store, credential, lines)?.into_iter();
    let mut next = || shown.next().expect("two lines were asked");
    Ok(CommitDetail {
        oid: oid.to_string(),
        tree: (commit.tree().ok_or(Error::Integrity("commit tree"))?).to_string(),
        parents: commit.parents().map(|parent| parent.to_string()).collect(),
        author: next(),
        committer: next(),
        message: String::from_utf8_lossy(commit.message()).into_owned(),
    })
}
/// Which commits of a history a page is asked for: all of them where both are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sought {
    /// the commits that changed what is at this path, in hex as a directory tells it
    pub path: String,
    /// the commits whose author is shown as this account or with this address
    pub author: String,
}
/// First-parent history. The projection includes all parents so the caller can
/// explicitly inspect other ancestry; it never hides this traversal choice.
pub fn history(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (after, gone): (Option<ObjectId>, Option<&std::sync::atomic::AtomicBool>),
    sought: &Sought,
    limit: usize,
) -> Result<Page<CommitSummary>> {
    if limit == 0 || limit > 100 {
        return Err(Error::Limit("history page size"));
    }
    let view = store.pack_view(credential, repository)?;
    let start = match after {
        Some(oid) => {
            super::reached::held(store, &view, (oid, gone))?;
            Some(oid)
        }
        None => view.refs.get(&view.default_branch),
    };
    let Some(start) = start else {
        return Ok(Page {
            items: vec![],
            next: None,
        });
    };
    if *sought != Sought::default() {
        return super::filtered::page(store, credential, &view, (start, gone), sought, limit);
    }
    let (mut page, lines) = {
        let stored = Stored(store, &view);
        let mut reader = Reader::new(&stored, gone);
        page(start, limit, STRUCTURED, |oid| reader.commit(oid))?
    };
    // whose the commits of the page are is asked once, for all of them
    let mut shown = signed::shown(store, credential, lines)?.into_iter();
    for item in &mut page.items {
        if let (Some(author), Some(committer)) = (shown.next(), shown.next()) {
            (item.author, item.committer) = (author, committer);
        }
    }
    Ok(page)
}

/// a commit as a page of history has it, and its two lines to be asked whose they are
pub(super) fn summary(oid: ObjectId, commit: &Commit) -> (CommitSummary, [Line; 2]) {
    let [author, committer] = signed::lines(commit);
    let summary = CommitSummary {
        oid: oid.to_string(),
        parents: commit.parents().map(|parent| parent.to_string()).collect(),
        author: author.signer.clone(),
        committer: committer.signer.clone(),
        timestamp: committer.signer.at.clone().unwrap_or_default(),
        message: String::from_utf8_lossy(commit.message()).into_owned(),
    };
    (summary, [author, committer])
}

/// The page that begins at `start`, each commit as `read` gives it. A message is
/// written whole, and written it can be several times what the commit is: the
/// page ends before the commit that would take what is written of it past
/// `bound`, and that commit begins the next. So does a commit there is nothing
/// left to read with of what a page may read. The first commit of a page is
/// written whatever its size, so every page goes on. Each commit is written as
/// its object has it, and its two lines are given beside the page, to be asked
/// whose they are.
fn page(
    start: ObjectId,
    limit: usize,
    bound: usize,
    mut read: impl FnMut(ObjectId) -> Result<(ObjectId, Commit)>,
) -> Result<(Page<CommitSummary>, Vec<Line>)> {
    let mut pending = Some(start);
    let mut items = Vec::new();
    let mut lines = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut written = 0;
    while items.len() < limit {
        let Some(asked) = pending else {
            break;
        };
        if !seen.insert(asked) {
            return Err(Error::Integrity("commit cycle"));
        }
        let (oid, commit) = match read(asked) {
            // what a page may read is used up: this commit begins the next
            Err(Error::Limit(READ)) if !items.is_empty() => break,
            other => other?,
        };
        let (summary, [author, committer]) = summary(oid, &commit);
        written += alt_json::to_vec(&summary)?.len();
        if written > bound && !items.is_empty() {
            break;
        }
        pending = commit.parents().next();
        items.push(summary);
        lines.extend([author, committer]);
    }
    let page = Page {
        items,
        next: pending.map(|v| v.to_string()),
    };
    Ok((page, lines))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alt_git_codec::{HashAlgo, ObjectKind};

    /// a line of `count` commits, each with a message of `bytes` bytes that are
    /// written as six each
    fn line(count: usize, bytes: usize) -> Vec<(ObjectId, Vec<u8>)> {
        let mut commits: Vec<(ObjectId, Vec<u8>)> = Vec::new();
        for _ in 0..count {
            let parent = commits.last().map(|(oid, _)| format!("parent {oid}\n"));
            let mut raw = format!(
                "tree {}\n{}author A <a@example.test> 1 +0000\ncommitter A <a@example.test> 1 +0000\n\n",
                "0".repeat(40),
                parent.unwrap_or_default()
            )
            .into_bytes();
            raw.resize(raw.len() + bytes, 1);
            let oid = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Commit, &raw);
            commits.push((oid, raw));
        }
        commits
    }

    #[test]
    fn a_page_of_history_ends_before_the_commit_that_takes_it_past_what_a_page_is_written_in() {
        let commits = line(5, 1000);
        let tip = commits.last().unwrap().0;
        let read = |oid: ObjectId| {
            let found = commits.iter().find(|(id, _)| *id == oid).unwrap();
            Ok((oid, Commit::parse(&found.1).unwrap()))
        };
        let written = |page: &Page<CommitSummary>| alt_json::to_vec(&page.items).unwrap().len();
        // each commit is written in a little over six thousand bytes
        let (all, lines) = page(tip, 100, usize::MAX, read).unwrap();
        assert_eq!(lines.len(), 10);
        assert_eq!((all.items.len(), all.next.is_none()), (5, true));
        assert!(written(&all) > 30_000);
        let some = page(tip, 100, 13_000, read).unwrap().0;
        assert_eq!(some.items.len(), 2);
        assert!(written(&some) <= 13_000);
        // the next page begins with the commit that did not fit
        assert_eq!(some.next, Some(commits[2].0.to_string()));
        let rest = page(commits[2].0, 100, 13_000, read).unwrap().0;
        assert_eq!(rest.items[0].oid, commits[2].0.to_string());
        // a commit past the bound by itself is a page of its own
        let one = page(tip, 100, 100, read).unwrap().0;
        assert_eq!(one.items.len(), 1);
        assert_eq!(one.next, Some(commits[3].0.to_string()));

        // what a page may read runs out at its third commit: it begins the next
        let mut reads = 0;
        let within = |oid: ObjectId| {
            reads += 1;
            if reads == 3 {
                return Err(Error::Limit(READ));
            }
            read(oid)
        };
        let short = page(tip, 100, usize::MAX, within).unwrap().0;
        assert_eq!(short.items.len(), 2);
        assert_eq!(short.next, Some(commits[2].0.to_string()));
        // a first commit that cannot be read is a page that fails
        let none = page(tip, 100, usize::MAX, |_| Err(Error::Limit(READ)));
        assert!(matches!(none, Err(Error::Limit(_))));
    }
}
