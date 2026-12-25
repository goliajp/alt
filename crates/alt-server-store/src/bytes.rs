use crate::{Error, Result};
use alt_remote_protocol::{ContentEntry, Scope};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

mod batch;
pub use batch::{ByteInput, MAX_PUT_BYTES, MAX_PUT_INPUTS};
mod segments;
pub(crate) use segments::ReadSession;
pub use segments::{DurableSegment, SegmentLocation, StoredReader};
mod volume;
pub use volume::{VolumeCapacity, volume_identity};

/// A dedicated, service-owned POSIX volume. The adapter never derives a path
/// from a repository display name, ref, URL or arbitrary client filename.
#[derive(Clone)]
pub struct ByteStore {
    root: PathBuf,
    /// what the marker of the volume says, where it is known
    identity: Option<Arc<alt_json::Value>>,
    /// see `packing_with`
    pub(crate) pack_compress: Option<alt_pack_segment::Compress>,
}
/// Verified bytes backed by a synchronized installation, or an existing stored
/// database record. Publication rechecks that record, current location and pin.
pub struct DurableBytes {
    file: DurableFile,
    location: Option<SegmentLocation>,
    segment_checksum: Option<[u8; 32]>,
    scope: Scope,
    blake3: String,
    bytes: u64,
}
enum DurableFile {
    Installed(Arc<File>),
    // This is a validated observation of an already stored DB member, not a
    // claim that metadata itself proves durability or payload integrity.
    Existing(segments::Stamp),
}
impl DurableBytes {
    pub(crate) fn existing(&self) -> bool {
        matches!(self.file, DurableFile::Existing(_))
    }
    fn installed_file(&self) -> Result<&Arc<File>> {
        match &self.file {
            DurableFile::Installed(file) => Ok(file),
            DurableFile::Existing(_) => Err(Error::Integrity("expected installed byte proof")),
        }
    }
    pub fn scope(&self) -> &Scope {
        &self.scope
    }
    pub fn blake3(&self) -> &str {
        &self.blake3
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn segment_id(&self) -> Option<&str> {
        self.location
            .as_ref()
            .map(|location| location.segment_id.as_str())
    }
    pub(crate) fn location(&self) -> Option<&SegmentLocation> {
        self.location.as_ref()
    }
    pub(crate) fn segment_checksum(&self) -> Option<&[u8; 32]> {
        self.segment_checksum.as_ref()
    }
}
impl ByteStore {
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
    fn repository(&self, scope: &Scope) -> Result<PathBuf> {
        scope.validate()?;
        let installation = self.root.join(&scope.installation_id);
        self.directory(&installation)?;
        let repository = installation.join(&scope.repository_instance_id);
        self.directory(&repository)?;
        Ok(repository)
    }
    fn destination(&self, scope: &Scope, digest: &str) -> Result<PathBuf> {
        check_digest(digest)?;
        Ok(self.repository(scope)?.join(digest))
    }
    /// Streaming bounded ingestion. An extra byte, short input, hash mismatch,
    /// disk error or failed directory sync prevents a durability proof.
    pub fn put(
        &self,
        scope: &Scope,
        digest: &str,
        bytes: u64,
        limit: u64,
        source: &mut dyn Read,
    ) -> Result<DurableBytes> {
        crate::telemetry::scope(scope);
        let mut phase =
            alt_server_telemetry::PhaseGuard::current(alt_server_telemetry::Phase::Persist);
        let result = self.put_inner(scope, digest, bytes, limit, source);
        if result.is_ok() {
            phase.add_bytes(bytes);
        }
        phase.finish(
            result
                .as_ref()
                .map(|_| alt_server_telemetry::Outcome::Ok)
                .unwrap_or_else(crate::telemetry::outcome),
        );
        result
    }
    fn put_inner(
        &self,
        scope: &Scope,
        digest: &str,
        bytes: u64,
        limit: u64,
        source: &mut dyn Read,
    ) -> Result<DurableBytes> {
        if bytes > limit {
            return Err(Error::Limit("payload bytes"));
        }
        self.check_volume()?;
        let destination = self.destination(scope, digest)?;
        let parent = destination
            .parent()
            .ok_or(Error::Integrity("storage parent"))?;
        let temp = stage(parent, digest, bytes, source)?;
        temp.as_file().sync_all()?;
        match temp.persist_noclobber(&destination) {
            Ok(file) => {
                file.sync_all()?;
            }
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                // Verify the incumbent; file existence is not a durability or
                // integrity proof, including after a previous process crash.
                self.verify(scope, digest, bytes)?.sync_all()?;
            }
            Err(error) => return Err(error.error.into()),
        }
        File::open(parent)?.sync_all()?;
        self.installed(scope, digest, bytes)
    }
    /// The proof of bytes a synchronized installation left here, as the record of
    /// their registration says. Whoever registers them reads and hashes them.
    pub(crate) fn installed(
        &self,
        scope: &Scope,
        digest: &str,
        bytes: u64,
    ) -> Result<DurableBytes> {
        Ok(DurableBytes {
            file: DurableFile::Installed(Arc::new(self.read(scope, digest, bytes)?)),
            location: None,
            segment_checksum: None,
            scope: scope.clone(),
            blake3: digest.into(),
            bytes,
        })
    }
    pub(crate) fn check_proof(&self, proof: &DurableBytes) -> Result<()> {
        if proof.existing() {
            return self.existing_reader(proof).map(|_| ());
        }
        if proof.location.is_some() {
            return self.check_segment_member_identity(proof);
        }
        let current = self
            .read_payload(
                &proof.scope,
                &proof.blake3,
                proof.bytes,
                proof.location.as_ref(),
            )?
            .metadata()?;
        let original = proof.installed_file()?.metadata()?;
        if current.dev() != original.dev() || current.ino() != original.ino() {
            return Err(Error::Precondition("durable object was replaced"));
        }
        Ok(())
    }
    pub fn read(&self, scope: &Scope, digest: &str, bytes: u64) -> Result<File> {
        let path = self.destination(scope, digest)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(alt_os::sys::O_NOFOLLOW | alt_os::sys::O_CLOEXEC)
            .open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() != bytes {
            return Err(Error::Integrity("stored payload type or size"));
        }
        Ok(file)
    }
    pub fn verify(&self, scope: &Scope, digest: &str, bytes: u64) -> Result<File> {
        use std::io::Seek;
        let mut file = self.read(scope, digest, bytes)?;
        let mut hash = alt_hash::blake3::Hasher::new();
        let mut buffer = [0u8; 65536];
        let mut remaining = bytes;
        while remaining > 0 {
            let n = file.read(&mut buffer[..remaining.min(65536) as usize])?;
            if n == 0 {
                return Err(Error::Integrity("stored payload truncated"));
            }
            hash.update(&buffer[..n]);
            remaining -= n as u64;
        }
        if file.read(&mut buffer[..1])? != 0 || hash.finalize().to_hex().as_str() != digest {
            return Err(Error::Integrity("stored payload hash"));
        }
        file.rewind()?;
        Ok(file)
    }
    /// The caller validates the manifest's contiguous chunk ranges first.
    /// Both identities matter: chunks describe this request, while the payload
    /// digest identifies the immutable stored object (including empty objects).
    pub(crate) fn verify_chunk_reader(mut file: impl Read, entry: &ContentEntry) -> Result<()> {
        let mut payload = alt_hash::blake3::Hasher::new();
        let mut buffer = [0u8; 65536];
        for chunk in &entry.chunks {
            let mut hash = alt_hash::blake3::Hasher::new();
            let mut remaining = chunk.bytes;
            while remaining > 0 {
                let n = file.read(&mut buffer[..remaining.min(65536) as usize])?;
                if n == 0 {
                    return Err(Error::Integrity("truncated chunk"));
                }
                hash.update(&buffer[..n]);
                payload.update(&buffer[..n]);
                remaining -= n as u64;
            }
            if hash.finalize().to_hex().as_str() != chunk.blake3 {
                return Err(Error::Integrity("chunk hash"));
            }
        }
        if file.read(&mut buffer[..1])? != 0 || payload.finalize().to_hex().as_str() != entry.blake3
        {
            return Err(Error::Integrity("stored payload hash"));
        }
        Ok(())
    }
    /// Only the GC coordinator calls this after a committed deleting marker.
    /// The DB marker must remain until this directory sync succeeds. A missing
    /// file is an idempotent retry, not permission to bypass the DB fence; where
    /// the volume is not there it tells nothing of the file.
    pub(crate) fn remove(&self, scope: &Scope, digest: &str) -> Result<()> {
        self.check_volume()?;
        let destination = self.destination(scope, digest)?;
        match fs::remove_file(&destination) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
        File::open(
            destination
                .parent()
                .ok_or(Error::Integrity("storage parent"))?,
        )?
        .sync_all()?;
        Ok(())
    }
}
fn stage(
    parent: &Path,
    digest: &str,
    bytes: u64,
    source: &mut dyn Read,
) -> Result<alt_os::temp::NamedTempFile> {
    let mut temp = alt_os::temp::NamedTempFile::new_in(parent)?;
    let mut hash = alt_hash::blake3::Hasher::new();
    let mut remaining = bytes;
    let mut buffer = [0u8; 65536];
    while remaining > 0 {
        let n = source.read(&mut buffer[..remaining.min(65536) as usize])?;
        if n == 0 {
            return Err(Error::Integrity("truncated payload"));
        }
        hash.update(&buffer[..n]);
        temp.write_all(&buffer[..n])?;
        remaining -= n as u64;
    }
    if source.read(&mut buffer[..1])? != 0 {
        return Err(Error::Integrity("payload longer than declared"));
    }
    if hash.finalize().to_hex().as_str() != digest {
        return Err(Error::Integrity("payload hash"));
    }
    Ok(temp)
}
pub(crate) fn check_digest(digest: &str) -> Result<()> {
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::Integrity("content address"));
    }
    Ok(())
}
