//! What a request selected, and which of it nobody has to send.
use super::kept::Kept;
use crate::database::Transaction;
use crate::{ByteStore, Error, Result};
use alt_remote_protocol::{ContentEntry, Manifest, Scope};
use std::collections::{BTreeMap, BTreeSet};

/// The entries made of other chunks than themselves whose content is published:
/// the chunks went when it was assembled, and nobody has to send them again. What
/// this request says of them is checked against the content when it is readied.
pub(super) fn published_whole(
    tx: &mut Transaction<'_>,
    bytes: &ByteStore,
    scope: &Scope,
    manifest: &Manifest,
    kept: &mut Kept,
) -> Result<BTreeSet<String>> {
    let digests: Vec<_> = (manifest.entries.iter())
        .filter(|entry| entry.git_oid.is_none())
        .filter(|entry| {
            entry
                .chunks
                .iter()
                .any(|chunk| chunk.blake3 != entry.blake3)
        })
        .map(|entry| entry.blake3.as_str())
        .collect();
    kept.ask(tx, bytes, scope, &digests)?;
    Ok((digests.into_iter())
        .filter(|digest| kept.has(digest))
        .map(Into::into)
        .collect())
}
/// This index is derived once from the validated immutable manifest. A digest
/// can be a whole entry in several roles and a chunk at the same time.
pub(super) struct SelectedContent<'a> {
    pub(super) bytes: u64,
    pub(super) entries: Vec<&'a ContentEntry>,
    pub(super) chunk: bool,
    /// some entry with these bytes, or made of this chunk, is neither a Git object
    /// the segments already give nor content published whole
    needed: bool,
}
impl SelectedContent<'_> {
    /// nothing has to be uploaded for these bytes
    pub(super) fn settled(&self) -> bool {
        !self.needed
    }
}
pub(super) fn selected_contents<'a>(
    manifest: &'a Manifest,
    held: &[bool],
    whole: &BTreeSet<String>,
) -> Result<BTreeMap<String, SelectedContent<'a>>> {
    let mut selected = BTreeMap::new();
    let blank = |bytes| SelectedContent {
        bytes,
        entries: Vec::new(),
        chunk: false,
        needed: false,
    };
    for (entry, held) in manifest.entries.iter().zip(held) {
        // a Git object needs its mapping beside the bytes
        let needed = !held && !(entry.git_oid.is_none() && whole.contains(&entry.blake3));
        let item = selected
            .entry(entry.blake3.clone())
            .or_insert_with(|| blank(entry.bytes));
        if item.bytes != entry.bytes {
            return Err(Error::Integrity("conflicting content sizes"));
        }
        item.entries.push(entry);
        item.needed |= needed;
        for chunk in &entry.chunks {
            let item = selected
                .entry(chunk.blake3.clone())
                .or_insert_with(|| blank(chunk.bytes));
            if item.bytes != chunk.bytes {
                return Err(Error::Integrity("conflicting content sizes"));
            }
            item.chunk = true;
            item.needed |= needed;
        }
    }
    Ok(selected)
}
