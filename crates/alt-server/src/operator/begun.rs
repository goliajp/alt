//! An instance is begun, and taken from one schema to the next: the two things
//! an operator does to a database that no running service does.
use super::{Config, Error, Result, create_private, read_regular};
use alt_server_store::{ByteStore, Store};
use std::path::Path;

/// Whether there is a file at `path`. One that cannot be looked for is not one that
/// is missing.
pub(super) fn there(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => {
            let name = named(path);
            let told = format!("whether {name} is there cannot be read: {error}");
            Err(Error::Refused(told))
        }
    }
}
fn named(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name().unwrap_or_default().to_string_lossy()
}

impl Config {
    /// Refuses a database that has an instance where `first` is missing, which was
    /// written before the database was: one without the other is never an
    /// initialization that was cut short.
    pub(super) fn not_begun(&self, first: &Path) -> Result<()> {
        if !begun(&mut self.client()?)? {
            return Ok(());
        }
        let name = named(first);
        Err(Error::Refused(format!(
            "the database has an instance, and {name} is missing where its volume is to be; see that the volume is mounted, that the path is the right one and what became of that file; only where the volume is lost restore a backup, into an empty database and a volume directory that does not exist yet"
        )))
    }
    pub fn initialize(&self, resume: bool) -> Result<Store> {
        self.validate()?;
        let cloud = self.cloud_runtime()?;
        let signing_key = self.signing_key()?;
        let marker = self.bytes_directory.join("instance.json");
        let marked = there(&marker)?;
        if !marked {
            // before anything is written
            self.not_begun(&marker)?;
        }
        ByteStore::open(&self.bytes_directory)?;
        if marked {
            if !resume {
                return Err(Error::Config(
                    "volume already initialized; explicit resume required",
                ));
            }
            self.check_volume()?;
        } else {
            if std::fs::read_dir(&self.bytes_directory)
                .map_err(|_| Error::File)?
                .next()
                .is_some()
            {
                return Err(Error::Config("new volume must be empty"));
            }
            create_private(
                &marker,
                &alt_json::to_vec(&self.volume_identity()?)
                    .map_err(|_| Error::Config("volume identity"))?,
            )?;
        }
        let bytes = self.bytes()?;
        let mut client = self.client()?;
        if begun(&mut client)? {
            if !resume {
                return Err(Error::Config(
                    "database already initialized; explicit resume required",
                ));
            }
            let mut store = Store::open(
                client,
                bytes,
                self.instance.clone(),
                signing_key,
                self.limits,
            )?;
            if let Some(cloud) = &cloud {
                cloud.check(&mut store)?;
            }
            Ok(store)
        } else if let Some(cloud) = cloud {
            if let Some(digest) = cloud.provision_digest() {
                return Ok(Store::initialize_cloud_provisioned(
                    client,
                    bytes,
                    self.instance.clone(),
                    signing_key,
                    self.limits,
                    cloud.audience(),
                    cloud.key_digest(),
                    digest,
                )?);
            }
            Ok(Store::initialize_cloud(
                client,
                bytes,
                self.instance.clone(),
                signing_key,
                self.limits,
                cloud.audience(),
                cloud.key_digest(),
            )?)
        } else {
            Ok(Store::initialize(
                client,
                bytes,
                self.instance.clone(),
                signing_key,
                self.limits,
            )?)
        }
    }
    /// Save the next configuration before the database commit. After a crash,
    /// the operator can query it directly; re-running this same operation does
    /// not silently choose a second generation or overwrite another config.
    pub fn migrate(&self, from: u32, output: &Path, email_key: Option<&Path>) -> Result<Self> {
        if self.cloud.is_some() {
            return Err(Error::Config(
                "Cloud migration requires coordinated platform generation binding",
            ));
        }
        self.check_volume()?;
        if !(alt_server_store::OLDEST_SCHEMA..alt_server_store::SCHEMA_VERSION).contains(&from) {
            return Err(Error::Config(alt_server_store::UNSUPPORTED_SOURCE_SCHEMA));
        }
        let mut next = self.for_its_container()?;
        next.named_email_key(email_key)?;
        next.instance.runtime_generation = next
            .instance
            .runtime_generation
            .checked_add(1)
            .ok_or(Error::Config("runtime generation overflow"))?;
        next.validate()?;
        let encoded =
            alt_json::to_vec_pretty(&next).map_err(|_| Error::Config("next configuration"))?;
        if output.exists() {
            if read_regular(output, 65536, true)? != encoded {
                return Err(Error::Config(
                    "next configuration already exists with different contents",
                ));
            }
            if next.open().is_ok() {
                return Ok(next);
            }
        } else {
            create_private(output, &encoded)?;
        }
        let client = self.client()?;
        let bytes = self.bytes()?;
        let key = self.signing_key()?;
        let migrated = Store::migrate(client, bytes, self.instance.clone(), key, self.limits, from);
        match migrated {
            Ok(store) if store.spec() == &next.instance => Ok(next),
            Err(alt_server_store::Error::OutcomeUnknown) if next.open().is_ok() => Ok(next),
            Err(error) => Err(error.into()),
            _ => Err(Error::Unknown),
        }
    }
}

/// whether the database has an instance: its tables and what it is are made at once
fn begun(client: &mut alt_pg::Client) -> Result<bool> {
    let made = "SELECT to_regclass('public.alt_instance') IS NOT NULL";
    let row = client.query_one(made, &[]).map_err(|_| Error::Database)?;
    Ok(row.get(0))
}
