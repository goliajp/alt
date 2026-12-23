//! What a request selected, and which of it nobody has to send.
use crate::database::Transaction;
use crate::lost::{lost, tell};
use crate::segments::locations;
use crate::store::unsigned;
use crate::{ByteStore, Error, Result};
use alt_remote_protocol::{ContentEntry, Manifest, Scope};
use std::collections::{BTreeMap, BTreeSet};

/// Which of `digests` the repository keeps for what it published, where the bytes
/// store still has them: what is lost there is sent again, and stored again. Bytes
/// that are there and changed are found when the request is readied.
pub(super) fn published_content(
    tx: &mut Transaction<'_>,
    bytes: &ByteStore,
    scope: &Scope,
    digests: &[&str],
) -> Result<BTreeSet<String>> {
    let repository = &scope.repository_instance_id;
    let rows = tx.query("SELECT b.blake3,b.bytes FROM alt_blobs b WHERE b.repository=$1 AND b.blake3=ANY($2) AND b.state='stored' AND EXISTS(SELECT 1 FROM alt_pins p WHERE p.repository=b.repository AND p.blake3=b.blake3 AND p.expires_at IS NULL)", &[repository,&digests])?;
    let mut published = BTreeMap::new();
    for row in rows {
        published.insert(row.get::<_, String>(0), unsigned(row.get(1))?);
    }
    let digests: Vec<_> = published.keys().map(String::as_str).collect();
    let locations = locations(tx, repository, &digests)?;
    let mut there = BTreeSet::new();
    for (digest, size) in &published {
        let place = locations.get(digest);
        match bytes.read_payload(scope, digest, *size, place) {
            Ok(_) => {
                there.insert(digest.clone());
            }
            Err(error) => tell(scope, digest, place, &lost(error)?),
        }
    }
    Ok(there)
}
/// The entries made of other chunks than themselves whose content is published:
/// the chunks went when it was assembled, and nobody has to send them again. What
/// this request says of them is checked against the content when it is readied.
pub(super) fn published_whole(
    tx: &mut Transaction<'_>,
    bytes: &ByteStore,
    scope: &Scope,
    manifest: &Manifest,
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
    let mut whole = BTreeSet::new();
    for batch in digests.chunks(crate::database::BATCH_ROWS) {
        whole.append(&mut published_content(tx, bytes, scope, batch)?);
    }
    Ok(whole)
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
