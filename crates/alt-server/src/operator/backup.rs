//! Encrypted, signed physical backups. The SQL archive and immutable bytes share
//! one fenced database snapshot. A completed manifest is published only after
//! the encrypted payload has been synced. Verification is not a restore drill.
use super::{Config, Error, Result, create_private, read_regular};
use alt_base64::STANDARD;
use alt_crypto::ed25519::{Signature, VerifyingKey};
use alt_os::process::{Child, Command, Stdio};
use alt_server_store::{ByteStore, MaintenanceSnapshot, SnapshotCatalog, Store};
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};

mod archive;
mod restore;
mod tools;
mod unread;
mod verify;
use archive::{append, blob_path, digest, regular, segment_path};
pub use restore::restore;
use tools::{Process, checked, postgres_command};
pub use unread::Unread;
pub use verify::{VerifiedBackup, verify};

const MANIFEST_LIMIT: usize = 64 * 1024 * 1024;
/// the entry of the email key in a backup of an instance that has one
const EMAIL_KEY: &str = "email.key";

/// What the objects were found to be before the snapshot: the operation, the
/// segments not read, and those that were, with whether a backup is made
/// with such.
type Found<'a> = (&'a str, Vec<Unread>, (alt_server_store::Read, bool));

/// Whether `recipient` reads as an age recipient: a classic X25519 one
/// (`age1…`, 62 characters) or a post-quantum hybrid one (`age1pq1…`,
/// about two thousand, what age-keygen makes from age 1.4 on). Both are
/// lowercase bech32; the age that encrypts says whether it can use it.
fn age_recipient(recipient: &str) -> bool {
    let most = match recipient.starts_with("age1pq1") {
        true => 2048,
        false => 128,
    };
    recipient.starts_with("age1")
        && recipient.len() <= most
        && recipient
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The directory `path` is in, where what a command writes on its way to `path`
/// is put: on the disk `path` is on, not among the temporary files of the host,
/// which may be small or kept in memory, and a backup is as large as the bytes
/// of the instance.
pub fn beside(path: &Path) -> Result<&Path> {
    match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => Ok(Path::new(".")),
        Some(parent) => Ok(parent),
        None => Err(Error::Config("a directory to write beside")),
    }
}
#[derive(Clone, Debug, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub struct FileDigest {
    pub bytes: u64,
    pub blake3: String,
}
#[derive(Clone, Debug, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub kind: String,
    #[json(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    pub catalog: SnapshotCatalog,
    pub files: BTreeMap<String, FileDigest>,
    pub payload: FileDigest,
    /// the segments that did not give back all of their objects when the backup
    /// was made, where it was made with such
    #[json(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<Unread>,
}
impl Manifest {
    /// whether the backup holds the key the addresses of accounts are digested with
    pub fn has_email_key(&self) -> bool {
        self.files.contains_key(EMAIL_KEY)
    }
}
#[derive(alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(crate) struct SignedManifest {
    manifest: Manifest,
    signature: String,
}
/// Physical access to the configuration, receipt key and database is required;
/// an HTTP administrator token alone cannot export passwords or signing keys.
/// The recipient is a public age key. Keep its private identity off the server.
pub fn create(
    config: &Config,
    schema: u32,
    recipient: &str,
    output: &Path,
    with_unread: bool,
) -> Result<Manifest> {
    // The older schema cannot record maintenance events. Its signed
    // completion manifest remains the authority; never migrate just to back up.
    let mut store = if schema == alt_server_store::SCHEMA_VERSION {
        Some(config.open()?)
    } else {
        None
    };
    // what the operator gave is looked at before the objects are read, which
    // takes long
    if !age_recipient(recipient) {
        return Err(Error::Config(
            "backup requires an age recipient (X25519, or post-quantum ML-KEM-768 + X25519)",
        ));
    }
    if output.try_exists().map_err(|_| Error::File)? {
        return Err(Error::Config("backup output must be a new directory"));
    }
    // a copy of segments that do not give their objects back is no backup,
    // unless it is asked for as that
    let (unread, read) = match &mut store {
        Some(store) => unread::found_besides(store, "backup", &Default::default())?,
        None => Default::default(),
    };
    if !unread.is_empty() && !with_unread {
        return Err(unread::not_backed_up(&unread));
    }
    let operation = alt_browser_auth::secret().map_err(Error::Random)?;
    if let Some(store) = &mut store {
        store.record_backup_event(&operation, alt_server_store::BackupEvent::Started)?;
    }
    let found = (operation.as_str(), unread, (read, with_unread));
    let result = create_inner(config, schema, recipient, output, (store.as_mut(), found));
    if let Some(store) = &mut store {
        let event = if result.is_ok() {
            alt_server_store::BackupEvent::Created
        } else {
            // This does not claim rollback. Inspect the manifest at the original
            // output location; a crash can leave only the start event.
            alt_server_store::BackupEvent::Unconfirmed
        };
        store
            .record_backup_event(&operation, event)
            .map_err(|_| Error::Unknown)?;
    }
    result
}
fn create_inner(
    config: &Config,
    schema: u32,
    recipient: &str,
    output: &Path,
    (store, (operation, mut unread, (read, with_unread))): (Option<&mut Store>, Found<'_>),
) -> Result<Manifest> {
    alt_server_store::check_backup_schema(schema).map_err(Error::Config)?;
    config.check_volume()?;
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(output)
        .map_err(|_| Error::Config("backup output must be a new directory"))?;
    let work = alt_os::temp::tempdir_in(beside(output)?).map_err(|_| Error::File)?;
    let mut client = config.client()?;
    let signing_key = config.signing_key()?;
    let snapshot = MaintenanceSnapshot::begin(
        &mut client,
        ByteStore::open(&config.bytes_directory)?,
        &config.instance,
        &signing_key,
        schema,
    )?;
    // what was published after the objects were read is read now, the writes
    // held behind the snapshot
    if let Some(store) = store {
        let (later, _) = unread::found_besides(store, "backup", &read)?;
        if !later.is_empty() && !with_unread {
            return Err(unread::not_backed_up(&later));
        }
        unread.extend(later);
    }
    let database = work.path().join("database.dump");
    let mut dump = Process(
        postgres_command(config, "pg_dump")?
            .args([
                "--format=custom",
                "--compress=none",
                "--no-owner",
                "--no-privileges",
                "--strict-names",
                "--schema=public",
            ])
            .arg(format!("--snapshot={}", snapshot.exported_snapshot()))
            .arg("--file")
            .arg(&database)
            .spawn()
            .map_err(|_| Error::Config("pg_dump unavailable"))?,
    );
    checked(&mut dump)?;
    let payload_path = output.join("payload.tar.age");
    let payload = OpenOptions::new()
        .write(true)
        .read(true)
        .create_new(true)
        .mode(0o600)
        .open(&payload_path)
        .map_err(|_| Error::File)?;
    let mut encrypt = Process(
        Command::new("age")
            .args(["--encrypt", "--recipient", recipient])
            .stdin(Stdio::piped())
            .stdout(payload.try_clone().map_err(|_| Error::File)?)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Error::Config("age encryption tool unavailable"))?,
    );
    let mut archive = alt_tar::Builder::new(encrypt.0.stdin.take().ok_or(Error::File)?);
    let mut files = BTreeMap::new();
    let key = signing_key.to_bytes().to_vec();
    let told = alt_json::to_vec(config).map_err(|_| Error::File)?;
    // the email key is an entry of its own, where the instance has one
    let email_key = config.email_key_kept()?;
    let written = [("receipt.key", Some(&key)), ("config.json", Some(&told))];
    let email_key = email_key.as_ref().map(|key| (EMAIL_KEY, Some(key)));
    for (name, content) in ([("database.dump", None)].into_iter())
        .chain(written)
        .chain(email_key)
    {
        let content = content.map(Vec::as_slice);
        let appended = archive::appended(&mut archive, (work.path(), name), content)?;
        files.insert(name.into(), appended);
    }
    for blob in &snapshot.catalog().blobs {
        let name = blob_path(blob);
        let description = append(&mut archive, &name, &mut snapshot.read_verified(blob)?)?;
        if description.blake3 != blob.blake3 || description.bytes != blob.bytes {
            return Err(Error::Config("snapshot bytes changed"));
        }
        files.insert(name, description);
    }
    for segment in &snapshot.catalog().pack_segments {
        let name = segment_path(segment);
        let description = append(
            &mut archive,
            &name,
            &mut snapshot.read_pack_segment(segment)?,
        )?;
        if description.blake3 != segment.blake3 || description.bytes != segment.bytes {
            return Err(Error::Config("snapshot bytes changed"));
        }
        files.insert(name, description);
    }
    drop(archive.finish().map_err(|_| Error::File)?);
    checked(&mut encrypt)?;
    payload.sync_all().map_err(|_| Error::File)?;
    let catalog = snapshot.catalog().clone();
    drop(snapshot);
    let manifest = Manifest {
        format: 1,
        kind: "disaster_recovery".into(),
        operation_id: Some(operation.into()),
        catalog,
        files,
        payload: digest(&mut regular(&payload_path)?)?,
        unread,
    };
    let encoded = alt_json::to_vec(&manifest).map_err(|_| Error::File)?;
    let signed = SignedManifest {
        signature: STANDARD.encode(signing_key.sign(&encoded).to_bytes()),
        manifest: manifest.clone(),
    };
    let completed = alt_json::to_vec_pretty(&signed).map_err(|_| Error::File)?;
    if completed.len() > MANIFEST_LIMIT {
        return Err(Error::Config("backup manifest exceeds supported size"));
    }
    // This no-clobber, synced file is the completion marker. Missing or invalid
    // manifests identify an incomplete backup even if the payload exists.
    create_private(&output.join("manifest.json"), &completed)?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::age_recipient;

    #[test]
    fn an_age_recipient_is_a_classic_or_a_post_quantum_one() {
        let classic = "age1lvyvwawkr0mcnnnncaghunadrqkmuf9e6507x9y920xxpp866cnql7dp2z";
        assert!(age_recipient(classic));
        // as long as the recipients age-keygen makes from age 1.4 on
        let hybrid = format!("age1pq1{}", "q".repeat(1952));
        assert!(age_recipient(&hybrid));
        let longer = format!("age1pq1{}", "q".repeat(2048));
        let long_classic = format!("age1{}", "q".repeat(125));
        for refused in [
            "nobody",
            "age1LVY",
            "AGE1abc",
            "age1 abc",
            &longer,
            &long_classic,
        ] {
            assert!(!age_recipient(refused), "{refused}");
        }
    }
}
