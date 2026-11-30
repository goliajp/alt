//! What a search for last changes found, as an answer tells it.
use super::{READ, Reader, display, hex, signed};
use crate::git_packs::id;
use alt_git_codec::Tree;
use alt_pack_segment::Oid;
use alt_server_store::{Error, Result};

/// The first line of what a commit says is told up to this many bytes: a
/// line of a list, which a longer one does not fit.
pub(super) const SUMMARY: usize = 200;

#[derive(alt_json::ToJson)]
pub struct LastPage {
    pub(super) commit: String,
    pub(super) path: String,
    pub(super) display_path: String,
    /// the entries this answer found, in the order of the directory, each
    /// with the commit that last changed it
    pub(super) entries: Vec<Last>,
    /// entries of the window of a path longer than is told are sought by no answer
    pub(super) entries_truncated: bool,
    /// those commits, each once
    pub(super) commits: Vec<Told>,
    /// how many entries of the window are sought still
    pub(super) pending: usize,
    /// what to ask with for those, where there are any
    pub(super) more: Option<String>,
    /// where the window after this one begins, when this is not the last
    pub(super) next: Option<String>,
}
#[derive(alt_json::ToJson)]
pub(super) struct Last {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) commit: String,
}
#[derive(alt_json::ToJson)]
pub(super) struct Told {
    pub(super) commit: String,
    /// The first line of what the commit says, up to two hundred bytes of
    /// it; none of a commit too large to be read for it.
    pub(super) summary: Option<String>,
    /// when it was committed, in seconds since the epoch
    pub(super) at: Option<String>,
}

/// what an answer is written in; the entries found past it are told by the next
const WRITTEN: usize = 512 * 1024;

/// The first line of what a commit says, up to [`SUMMARY`] bytes of it and
/// no part of a character.
fn summary(message: &[u8]) -> String {
    let line = message.split(|b| *b == b'\n').next().unwrap_or_default();
    let mut cut = line.len().min(SUMMARY);
    while cut < line.len() && cut > 0 && line[cut] & 0xc0 == 0x80 {
        cut -= 1;
    }
    display(&line[..cut])
}

/// The commit `by` as an answer tells it, read for what it says. The first
/// commit an answer reads has all an answer may read: one that is not read
/// then is never read whole, and is told by its id alone. None where what an
/// answer may read is used up by the commits read before.
fn said(reader: &mut Reader, by: Oid, first: bool) -> Result<Option<Told>> {
    let (summary, at) = match reader.commit(id(&by)) {
        Ok((_, read)) => {
            let [_, committer] = signed::lines(&read);
            (Some(summary(read.message())), committer.signer.at)
        }
        Err(Error::Limit(READ)) if first => (None, None),
        Err(Error::Limit(READ)) => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(Some(Told {
        commit: id(&by).to_string(),
        summary,
        at,
    }))
}

/// the entries found, each by its place in the directory with the commit that changed it
pub(super) type Found = Vec<(usize, Oid)>;

/// What was found, told within what an answer is written in: the entries in
/// the order of the directory, and each commit once. A commit is read for
/// what it says; one too large for that is told without. Entries found that
/// are past what the answer is written in, or what it may read, are given
/// back to be sought at the commits that changed them.
pub(super) fn told(
    reader: &mut Reader,
    (raw_path, target): (&[u8], &Tree),
    found: Found,
) -> Result<(Vec<Last>, Vec<Told>, Found)> {
    let (mut entries, mut commits, mut written) = (Vec::new(), Vec::<Told>::new(), 0);
    let mut found = found.into_iter();
    while let Some((index, by)) = found.next() {
        let commit = id(&by).to_string();
        let mut new = None;
        if !commits.iter().any(|told| told.commit == commit) {
            // what an answer may read is used up: the rest is told by the next
            let Some(told) = said(reader, by, commits.is_empty())? else {
                let untold = std::iter::once((index, by)).chain(found).collect();
                return Ok((entries, commits, untold));
            };
            new = Some(told);
        }
        let name = &target.entries[index].name;
        let whole = match raw_path.is_empty() {
            true => name.to_vec(),
            false => [raw_path, b"/", name].concat(),
        };
        let entry = Last {
            name: display(name),
            path: hex(&whole),
            commit,
        };
        written += alt_json::to_vec(&entry)?.len() + alt_json::to_vec(&new)?.len();
        if written > WRITTEN && !entries.is_empty() {
            return Ok((
                entries,
                commits,
                std::iter::once((index, by)).chain(found).collect(),
            ));
        }
        entries.push(entry);
        commits.extend(new);
    }
    Ok((entries, commits, Vec::new()))
}
