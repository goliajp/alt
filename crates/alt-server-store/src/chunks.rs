use crate::Jsonb;
use crate::requests::{active, check_key, upload_pin, upload_selection};
use crate::store::{authorize, instance, integer, now};
use crate::{ByteStore, Credential, Error, Result, Store};
use alt_remote_protocol::{Chunk, ContentEntry, ContentKind, Publication, RequestKey, Scope};
use std::collections::BTreeMap;
use std::io::Read;

pub use alt_remote_protocol::UploadStatus;
impl Store {
    pub(crate) fn upload_chunks_once(
        &mut self,
        credential: &Credential,
        key: &RequestKey,
    ) -> Result<(BTreeMap<String, u64>, Vec<String>)> {
        let mut tx = crate::reading::transaction(&mut self.client, &self.spec)?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let current =
            crate::reading::snapshot(&mut tx, &self.spec, &key.scope.repository_instance_id)?;
        let auth = authorize(&mut tx, &self.spec, credential, &current)?;
        check_key(key, &current.scope, &auth.actor_id)?;
        let row = crate::reading::upload_request(&mut tx, key)?.ok_or(Error::Unauthorized)?;
        let time = now(&mut tx)?;
        active(&row, time)?;
        let publication: Publication = row.get::<_, Jsonb>("publication").read()?;
        alt_repository_service::authorize_intent(&publication, &current, &auth, self.limits, time)?;
        let chunks: BTreeMap<String, u64> = tx.query("SELECT blake3,chunk_bytes FROM alt_request_content WHERE repository=$1 AND epoch=$2 AND actor_id=$3 AND request_id=$4 AND chunk_bytes IS NOT NULL ORDER BY blake3", &[&key.scope.repository_instance_id,&integer(key.scope.recovery_epoch)?,&key.actor_id,&key.request_id])?
            .into_iter().map(|row| Ok((row.get(0), crate::store::unsigned(row.get(1))?))).collect::<Result<_>>()?;
        let rows = tx.query("SELECT c.blake3 FROM alt_request_content c JOIN alt_blobs b ON b.repository=c.repository AND b.blake3=c.blake3 JOIN alt_pins p ON p.repository=c.repository AND p.blake3=c.blake3 WHERE c.repository=$1 AND c.epoch=$2 AND c.actor_id=$3 AND c.request_id=$4 AND c.verified AND b.state<>'deleting' AND p.pin_id=$5 AND p.expires_at>$6 ORDER BY c.blake3", &[&key.scope.repository_instance_id,&integer(key.scope.recovery_epoch)?,&key.actor_id,&key.request_id,&upload_pin(key),&integer(time)?])?;
        let mut verified: Vec<_> = rows
            .into_iter()
            .map(|r| r.get::<_, String>(0))
            .filter(|digest| chunks.contains_key(digest))
            .collect();
        verified.sort();
        tx.commit()?;
        Ok((chunks, verified))
    }
    pub fn upload_status(
        &mut self,
        credential: &Credential,
        key: &RequestKey,
    ) -> Result<UploadStatus> {
        let (_, verified_chunks) = self.upload_chunks(credential, key)?;
        Ok(UploadStatus { verified_chunks })
    }
    pub(crate) fn selected_chunk_once(
        &mut self,
        credential: &Credential,
        key: &RequestKey,
        digest: &str,
    ) -> Result<u64> {
        alt_task::check_id(digest).map_err(|_| Error::Unauthorized)?;
        let mut tx = crate::reading::transaction(&mut self.client, &self.spec)?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let current =
            crate::reading::snapshot(&mut tx, &self.spec, &key.scope.repository_instance_id)?;
        let auth = authorize(&mut tx, &self.spec, credential, &current)?;
        check_key(key, &current.scope, &auth.actor_id)?;
        let row = crate::reading::upload_request(&mut tx, key)?.ok_or(Error::Unauthorized)?;
        let time = now(&mut tx)?;
        active(&row, time)?;
        let publication: Publication = row.get::<_, Jsonb>("publication").read()?;
        alt_repository_service::authorize_intent(&publication, &current, &auth, self.limits, time)?;
        let bytes = upload_selection(&mut tx, key, digest)?
            .and_then(|s| s.chunk_bytes)
            .ok_or(Error::Unauthorized)?;
        tx.commit()?;
        Ok(bytes)
    }
    pub fn upload_chunk(
        &mut self,
        credential: &Credential,
        key: &RequestKey,
        digest: &str,
        source: &mut dyn Read,
    ) -> Result<()> {
        let bytes = self.selected_chunk(credential, key, digest)?;
        let proof = self
            .bytes
            .put(&key.scope, digest, bytes, self.limits.chunk_bytes, source)?;
        let entry = ContentEntry {
            kind: ContentKind::Attachment,
            blake3: digest.into(),
            bytes,
            git_oid: None,
            chunks: vec![Chunk {
                offset: 0,
                bytes,
                blake3: digest.into(),
            }],
        };
        self.register_upload(credential, key, &entry, &proof, true)
    }
    /// Assemble exact selected chunks, then pass through the ordinary content
    /// and Git mapping checks. Chunks alone can never publish a ref.
    pub fn assemble_content(
        &mut self,
        credential: &Credential,
        key: &RequestKey,
        digest: &str,
    ) -> Result<()> {
        let (entries, verified) = self.selected_upload_state(credential, key, digest)?;
        if verified {
            // what was published was granted when the request began: there are no
            // chunks to assemble it from. A Git object is held by the segments,
            // other content is there as it is
            let mut git = entries.iter().filter(|e| e.git_oid.is_some()).peekable();
            if git.peek().is_none() {
                return Ok(());
            }
            let published = self.published(&key.scope.repository_instance_id)?;
            let mut held = true;
            for entry in git {
                held &= published.holds_entry(entry)?;
            }
            if held {
                return Ok(());
            }
        }
        let (_, verified) = self.upload_chunks(credential, key)?;
        let entry = &entries[0];
        if entry
            .chunks
            .iter()
            .any(|c| verified.binary_search(&c.blake3).is_err())
        {
            return Err(Error::Precondition("selected chunks incomplete"));
        }
        let digests: Vec<_> = entry.chunks.iter().map(|c| c.blake3.as_str()).collect();
        let locations = self.selected_locations(credential, key, &digests)?;
        let whole = matches!(entry.chunks.as_slice(), [only] if only.blake3 == entry.blake3);
        let proof = if whole && !locations.contains_key(digest) {
            self.bytes.installed(&key.scope, digest, entry.bytes)?
        } else {
            let mut reader = ChunkReader {
                bytes: self.bytes.clone(),
                scope: key.scope.clone(),
                chunks: entry.chunks.clone().into_iter(),
                current: None,
                locations,
            };
            self.bytes.put(
                &key.scope,
                digest,
                entry.bytes,
                self.limits.object_bytes,
                &mut reader,
            )?
        };
        for entry in entries {
            self.register_content(credential, key, &entry, &proof)?;
        }
        Ok(())
    }
}
struct ChunkReader {
    bytes: ByteStore,
    scope: Scope,
    chunks: std::vec::IntoIter<Chunk>,
    current: Option<crate::StoredReader>,
    locations: crate::segments::Locations,
}
impl Read for ChunkReader {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }
        loop {
            if let Some(file) = &mut self.current {
                let count = file.read(output)?;
                if count > 0 {
                    return Ok(count);
                }
                self.current = None;
            }
            let Some(chunk) = self.chunks.next() else {
                return Ok(0);
            };
            self.current = Some(
                self.bytes
                    .read_payload(
                        &self.scope,
                        &chunk.blake3,
                        chunk.bytes,
                        self.locations.get(&chunk.blake3),
                    )
                    .map_err(std::io::Error::other)?,
            );
        }
    }
}
