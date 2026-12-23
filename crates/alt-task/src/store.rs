use crate::{Artifact, Error, Record, Result, check_id};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
};

/// A separate private store: no Git object mapping is created here. The lock
/// covers both the blob catalog and immutable record publication.
pub struct Store {
    directory: PathBuf,
    blobs: alt_store::BlobStore,
    _lock: Locked,
}
/// What a store has of an artifact.
pub enum Held {
    Whole(Vec<u8>),
    Absent,
    /// it was stored, and a part of it is damaged or gone
    Damaged(alt_store::StoreError),
}
/// The lock file, locked: let go of by unlocking it wherever this is
/// dropped. A close alone waits on any child made just now.
struct Locked(File);
impl Drop for Locked {
    fn drop(&mut self) {
        let _ = alt_os::lock::release(&self.0);
    }
}
#[derive(alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
struct Envelope<T> {
    schema_version: u32,
    hash_algorithm: String,
    kind: String,
    record: T,
}
fn decode<T: Record>(bytes: &[u8]) -> Result<T> {
    let envelope: Envelope<T> = alt_json::from_slice(bytes)?;
    if envelope.schema_version != 1
        || envelope.hash_algorithm != "blake3"
        || envelope.kind != T::KIND
    {
        return Err(Error::Invalid("unsupported record envelope".into()));
    }
    envelope.record.validate()?;
    Ok(envelope.record)
}
/// The store of artifacts in `directory`: what does not open of it is named.
fn opened(directory: PathBuf) -> Result<alt_store::BlobStore> {
    let blobs = alt_store::BlobStore::open_deferred(
        &directory,
        alt_store::BlobOptions::default(),
        None,
        Default::default(),
    )
    .map_err(|error| Error::Unopened(directory, error))?;
    // the blob map is opened by the first question it has to answer
    if let Err(error) = blobs.appended_lens() {
        return Err(Error::Unopened(blobs.map_path(), error));
    }
    Ok(blobs)
}
impl Store {
    pub fn open(directory: &Path) -> Result<Self> {
        fs::create_dir_all(directory)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join("lock"))?;
        loop {
            match alt_os::sys::flock(&lock, alt_os::sys::LOCK_EX) {
                Ok(()) => break,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        let lock = Locked(lock);
        fs::create_dir_all(directory.join("records"))?;
        let blobs = opened(directory.join("blobs"))?;
        File::open(directory.join("blobs"))?.sync_all()?;
        File::open(directory)?.sync_all()?;
        if let Some(parent) = directory.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(Self {
            directory: directory.into(),
            blobs,
            _lock: lock,
        })
    }
    pub fn put_blob(&mut self, bytes: &[u8]) -> Result<Artifact> {
        let id = self.blobs.put(bytes)?;
        Ok(Artifact {
            blake3: id.to_string(),
            bytes: bytes.len() as u64,
        })
    }
    /// Spool mutable input into a private file before mapping it. Never mmap a
    /// caller's live file, which could be truncated while CDC reads it.
    pub fn capture(&mut self, input: &mut dyn Read) -> Result<Artifact> {
        let (bytes, id) = self.spooled(input, alt_store::BlobStore::put)?;
        Ok(Artifact {
            blake3: id.to_string(),
            bytes,
        })
    }
    /// [`Self::capture`] of what is held and damaged ([`Held::Damaged`]): the
    /// parts of it that do not read are stored anew, and are on the disk when this
    /// returns. Says whether there were any.
    pub fn restore(&mut self, input: &mut dyn Read) -> Result<bool> {
        let (_, written) = self.spooled(input, alt_store::BlobStore::restore)?;
        self.blobs.fsync()?;
        Ok(written)
    }
    fn spooled<T>(
        &mut self,
        input: &mut dyn Read,
        store: impl Fn(
            &mut alt_store::BlobStore,
            &[u8],
        ) -> std::result::Result<T, alt_store::StoreError>,
    ) -> Result<(u64, T)> {
        let mut temporary = alt_os::temp::tempfile_in(&self.directory)?;
        let bytes = std::io::copy(input, &mut temporary)?;
        temporary.flush()?;
        temporary.rewind()?;
        let stored = if bytes == 0 {
            store(&mut self.blobs, b"")?
        } else {
            let map = unsafe { alt_os::map::Mmap::map(&temporary)? };
            store(&mut self.blobs, &map)?
        };
        Ok((bytes, stored))
    }
    pub fn blob(&self, artifact: &Artifact) -> Result<Vec<u8>> {
        check_id(&artifact.blake3)?;
        let id = alt_input::unhex(&artifact.blake3)?;
        let bytes = self
            .blobs
            .get(alt_store::BlobId(id.try_into().expect("checked 32 bytes")))?;
        if bytes.len() as u64 != artifact.bytes {
            return Err(Error::Invalid("artifact length mismatch".into()));
        }
        Ok(bytes)
    }
    /// [`Self::blob`], and what there is of it where it does not read
    pub fn held_blob(&self, artifact: &Artifact) -> Result<Held> {
        match self.blob(artifact) {
            Ok(bytes) => Ok(Held::Whole(bytes)),
            Err(Error::Blob(alt_store::StoreError::BlobNotFound(_))) => Ok(Held::Absent),
            Err(Error::Blob(error)) if error.is_damage() => Ok(Held::Damaged(error)),
            Err(error) => Err(error),
        }
    }
    pub fn verify_blob(&self, artifact: &Artifact) -> Result<()> {
        self.blob(artifact).map(|_| ())
    }
    pub fn publish<T: Record>(&mut self, record: &T) -> Result<String> {
        let bytes = alt_json::to_vec(&Envelope {
            schema_version: 1,
            hash_algorithm: "blake3".into(),
            kind: T::KIND.into(),
            record,
        })?;
        self.retain_source_record::<T>(&record.id()?, &bytes)
    }
    /// Retain a validated original envelope without rewriting its bytes or
    /// claiming that its creator request ran here. Completion/origin checks
    /// belong to the caller's verified publication import.
    ///
    /// An existing canonical record is kept. Alternate original encodings must
    /// remain in the caller's immutable received package.
    pub fn retain_source_record<T: Record>(&mut self, id: &str, bytes: &[u8]) -> Result<String> {
        check_id(id)?;
        let record: T = decode(bytes)?;
        if record.id()? != id {
            return Err(Error::Invalid(
                "source record content does not match its address".into(),
            ));
        }
        let directory = self.directory.join("records").join(T::KIND);
        fs::create_dir_all(&directory)?;
        let destination = directory.join(format!("{id}.json"));
        if destination.exists() {
            let previous: T = decode(&fs::read(&destination)?)?;
            if previous.id()? != id {
                return Err(Error::Invalid("immutable record content mismatch".into()));
            }
            return Ok(id.into());
        }
        self.blobs.fsync()?;
        let mut file = alt_os::temp::NamedTempFile::new_in(&directory)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(&destination)
            .map_err(|error| error.error)?;
        File::open(&directory)?.sync_all()?;
        File::open(self.directory.join("records"))?.sync_all()?;
        Ok(id.into())
    }
    pub fn load<T: Record>(&self, id: &str) -> Result<T> {
        self.source_record(id).map(|(record, _)| record)
    }
    /// Read a validated record and its original envelope bytes for explicit
    /// publication. Re-encoding the record is not its original source payload.
    pub fn source_record<T: Record>(&self, id: &str) -> Result<(T, Vec<u8>)> {
        check_id(id)?;
        let bytes = fs::read(
            self.directory
                .join("records")
                .join(T::KIND)
                .join(format!("{id}.json")),
        )?;
        let record: T = decode(&bytes)?;
        if record.id()? != id {
            return Err(Error::Invalid(
                "record content does not match its address".into(),
            ));
        }
        Ok((record, bytes))
    }
    pub fn list<T: Record>(&self) -> Result<Vec<(String, T)>> {
        let directory = self.directory.join("records").join(T::KIND);
        let mut records = Vec::new();
        let entries = match fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(records),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".json")) else {
                continue;
            };
            records.push((id.into(), self.load(id)?));
        }
        records.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(records)
    }
}
