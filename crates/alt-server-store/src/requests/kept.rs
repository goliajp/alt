//! What the repository keeps of the contents a request selects, and which of it the
//! bytes store no longer has.
use crate::bytes::ReadSession;
use crate::database::Transaction;
use crate::lost::{lost, tell};
use crate::segments::locations;
use crate::store::unsigned;
use crate::{ByteStore, Result, SegmentLocation, Store};
use alt_remote_protocol::{Manifest, Scope};
use std::collections::{BTreeMap, BTreeSet};

/// The size and the place the database has for a content.
type Registered = (u64, Option<SegmentLocation>);

/// What was found where a content is registered.
struct Seen {
    registered: Registered,
    lost: Option<String>,
}

/// The contents that need not be sent. Their bytes are looked for before the row of
/// the repository is locked, which every other change to it waits for: under the lock
/// only those are looked for whose registration is another by then.
pub(super) struct Kept {
    seen: BTreeMap<String, Seen>,
    asked: BTreeSet<String>,
    kept: BTreeSet<String>,
}

impl Store {
    pub(super) fn look_for(
        &mut self,
        scope: &Scope,
        manifest: &Manifest,
        held: &[bool],
    ) -> Result<Kept> {
        let mut digests = BTreeSet::new();
        for (entry, _) in manifest.entries.iter().zip(held).filter(|(_, held)| !*held) {
            digests.insert(entry.blake3.as_str());
            digests.extend(entry.chunks.iter().map(|chunk| chunk.blake3.as_str()));
        }
        let digests: Vec<_> = digests.into_iter().collect();
        let mut tx = crate::reading::transaction(&mut self.client, &self.spec)?;
        let mut found = BTreeMap::new();
        for batch in digests.chunks(crate::database::BATCH_ROWS) {
            found.append(&mut registered(&mut tx, scope, batch)?);
        }
        tx.commit()?;
        let mut seen = BTreeMap::new();
        for (digest, looked) in look(&self.bytes, scope, found) {
            // what does not read now is looked for again under the lock
            if let Ok(looked) = looked {
                seen.insert(digest, looked);
            }
        }
        Ok(Kept {
            seen,
            asked: BTreeSet::new(),
            kept: BTreeSet::new(),
        })
    }
}

impl Kept {
    /// Finds out which of `digests` the repository keeps for what it published, where
    /// the bytes store still has them: what is lost there is sent again, and stored
    /// again. Bytes that are there and changed are found when the request is readied.
    pub(super) fn ask(
        &mut self,
        tx: &mut Transaction<'_>,
        bytes: &ByteStore,
        scope: &Scope,
        digests: &[&str],
    ) -> Result<()> {
        let new: Vec<_> = (digests.iter().copied())
            .filter(|digest| self.asked.insert((*digest).into()))
            .collect();
        for batch in new.chunks(crate::database::BATCH_ROWS) {
            let mut changed = BTreeMap::new();
            for (digest, registered) in registered(tx, scope, batch)? {
                match self.seen.remove(&digest) {
                    Some(seen) if seen.registered == registered => self.found(scope, digest, seen),
                    _ => {
                        changed.insert(digest, registered);
                    }
                }
            }
            for (digest, seen) in look(bytes, scope, changed) {
                self.found(scope, digest, seen?);
            }
        }
        Ok(())
    }
    fn found(&mut self, scope: &Scope, digest: String, seen: Seen) {
        match seen.lost {
            Some(why) => tell(scope, &digest, seen.registered.1.as_ref(), &why),
            None => {
                self.kept.insert(digest);
            }
        }
    }
    /// Whether `digest` was asked for and is kept.
    pub(super) fn has(&self, digest: &str) -> bool {
        self.kept.contains(digest)
    }
}

/// Where the published contents among `digests` are registered.
fn registered(
    tx: &mut Transaction<'_>,
    scope: &Scope,
    digests: &[&str],
) -> Result<BTreeMap<String, Registered>> {
    let repository = &scope.repository_instance_id;
    let rows = tx.query("SELECT b.blake3,b.bytes FROM alt_blobs b WHERE b.repository=$1 AND b.blake3=ANY($2) AND b.state='stored' AND EXISTS(SELECT 1 FROM alt_pins p WHERE p.repository=b.repository AND p.blake3=b.blake3 AND p.expires_at IS NULL)", &[repository,&digests])?;
    let mut published = BTreeMap::new();
    for row in rows {
        published.insert(row.get::<_, String>(0), unsigned(row.get(1))?);
    }
    let digests: Vec<_> = published.keys().map(String::as_str).collect();
    let mut locations = locations(tx, repository, &digests)?;
    Ok((published.into_iter())
        .map(|(digest, size)| {
            let place = locations.remove(&digest);
            (digest, (size, place))
        })
        .collect())
}

/// Looks for the bytes of each content where it is registered.
fn look(
    bytes: &ByteStore,
    scope: &Scope,
    registered: BTreeMap<String, Registered>,
) -> Vec<(String, Result<Seen>)> {
    let mut registered: Vec<_> = registered.into_iter().collect();
    // the index of a segment is read once for all that is in it
    registered.sort_by(|(_, (_, a)), (_, (_, b))| {
        let segment =
            |place: &Option<SegmentLocation>| place.as_ref().map(|p| p.segment_id.clone());
        segment(a).cmp(&segment(b))
    });
    let session = ReadSession::new(bytes, scope);
    (registered.into_iter())
        .map(|(digest, (size, place))| {
            let lost = match session.read(&digest, size, place.as_ref()) {
                Ok(_) => Ok(None),
                Err(error) => lost(bytes, error).map(Some),
            };
            let registered = (size, place);
            (digest, lost.map(|lost| Seen { registered, lost }))
        })
        .collect()
}
