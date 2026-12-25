//! Explicit instance configuration and local operator operations. Runtime open
//! never initializes, migrates, or bootstraps an identity on configuration loss.
use crate::{HttpOptions, NativeOptions, StoreFactory};
use alt_remote_protocol::Limits;
use alt_server_store::{ByteStore, InstanceSpec};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

pub mod backup;
mod begun;
mod bounds;
mod change_links;
mod error;
mod files;
mod keys;
pub mod provision;
mod reading;
pub mod scrub;
mod validate;
pub use bounds::HttpBounds;
pub use error::{Error, Result};
pub use files::{create_private, read_regular, read_token};

#[derive(Clone, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub struct Config {
    #[json(default, skip_serializing_if = "Vec::is_empty")]
    pub change_links: Vec<crate::change_links::ChannelConfig>,
    #[json(default, skip_serializing_if = "Option::is_none")]
    pub portable: Option<alt_portable::http::Bounds>,
    #[json(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<CloudConfig>,
    pub version: u32,
    pub instance: InstanceSpec,
    /// Name of an explicit environment variable, never the DB secret itself.
    pub database_environment: String,
    pub bytes_directory: PathBuf,
    pub receipt_key_file: PathBuf,
    /// what the addresses of accounts are digested with; see `keys`
    #[json(default, skip_serializing_if = "Option::is_none")]
    pub email_key_file: Option<PathBuf>,
    /// The supplied listener is a private loopback origin behind the packaged
    /// HTTPS edge. Public plaintext listeners are deliberately unavailable.
    pub listen: SocketAddr,
    pub limits: Limits,
    pub tasks: alt_task_service::TaskLimits,
    pub http: HttpBounds,
    #[json(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<BrowserConfig>,
}
#[derive(Clone, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub struct CloudConfig {
    #[json(default, skip_serializing_if = "Option::is_none")]
    pub provision_digest: Option<String>,
    #[json(with = "alt_json_serde::bridge")]
    pub audience: golia_platform_contract::Audience,
    pub runtime_credential_file: PathBuf,
}
#[derive(Clone, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub struct BrowserConfig {
    pub public_origin: String,
    pub assets_directory: PathBuf,
    pub session_ttl_ms: u64,
}
impl Config {
    /// Accept either an explicitly issued raw operator secret or the private,
    /// origin-bound envelope produced by `alt auth login`.
    pub fn read_credential(&self, path: &Path) -> Result<String> {
        let bytes = read_regular(path, 16_384, true)?;
        if bytes.first() != Some(&b'{') {
            return read_token(path);
        }
        let value: alt_remote_protocol::login::SavedCredential =
            alt_json::from_slice(&bytes).map_err(|_| Error::Config("credential file encoding"))?;
        value
            .validate()
            .map_err(|_| Error::Config("credential file fields"))?;
        let key: String = self
            .signing_key()?
            .verifying_key()
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if self.browser.as_ref().map(|b| b.public_origin.as_str()) != Some(value.origin.as_str())
            || self.instance.installation_id != value.installation_id
            || value.receipt_public_key != key
        {
            return Err(Error::Config("credential belongs to a different instance"));
        }
        Ok(value.access_token)
    }
    pub fn read(path: &Path) -> Result<Self> {
        let bytes = read_regular(path, 65536, false)?;
        let mut config: Self =
            alt_json::from_slice(&bytes).map_err(|_| Error::Config("configuration JSON"))?;
        let parent = std::fs::canonicalize(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new(".")),
        )
        .map_err(|_| Error::File)?;
        change_links::load(&mut config, &parent)?;
        config.email_key_beside(&parent);
        for item in [&mut config.bytes_directory, &mut config.receipt_key_file] {
            if item.is_relative() {
                *item = parent.join(&*item);
            }
        }
        if let Some(browser) = &mut config.browser
            && browser.assets_directory.is_relative()
        {
            browser.assets_directory = parent.join(&browser.assets_directory);
        }
        if let Some(cloud) = &mut config.cloud
            && cloud.runtime_credential_file.is_relative()
        {
            cloud.runtime_credential_file = parent.join(&cloud.runtime_credential_file);
        }
        for channel in &mut config.change_links {
            for path in [
                &mut channel.local_credential_file,
                &mut channel.peer_credential_file,
            ] {
                if path.is_relative() {
                    *path = parent.join(&*path);
                }
            }
        }
        config.validate()?;
        // Backups serialize the effective configuration, including separately
        // loaded Cloud settings and resolved paths, into a bounded archive entry.
        if alt_json::to_vec(&config)
            .map_err(|_| Error::Config("configuration encoding"))?
            .len()
            > 65536
        {
            return Err(Error::Config("effective configuration size"));
        }
        Ok(config)
    }
    pub fn database(&self) -> Result<alt_pg::Config> {
        self.validate()?;
        let value = std::env::var(&self.database_environment)
            .map_err(|_| Error::Config("required database environment missing"))?;
        let mut config: alt_pg::Config = value
            .parse()
            .map_err(|_| Error::Config("database connection parameters"))?;
        // The v1 POSIX adapter uses a local DB socket/sidecar. A remote DB needs
        // an explicit TLS adapter, never an implicit plaintext downgrade.
        let local = match config.host() {
            Some(alt_pg::Host::Tcp(host)) => host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback()),
            Some(alt_pg::Host::Unix(path)) => path.is_absolute(),
            None => false,
        };
        if !local || config.hostaddr().is_some_and(|ip| !ip.is_loopback()) {
            return Err(Error::Config(
                "database must use an explicit local socket or literal loopback address",
            ));
        }
        config.set_connect_timeout(Duration::from_millis(self.http.database_connect_timeout_ms));
        Ok(config)
    }
    pub fn client(&self) -> Result<alt_pg::Client> {
        let mut client = self.database()?.connect().map_err(|_| Error::Database)?;
        let timeout = self.http.database_statement_timeout_ms;
        client
            .batch_execute(&format!(
                "SET statement_timeout={timeout}; SET lock_timeout={timeout}"
            ))
            .map_err(|_| Error::Database)?;
        Ok(client)
    }
    pub fn cloud_runtime(&self) -> Result<Option<std::sync::Arc<crate::cloud::Runtime>>> {
        self.validate()?;
        self.cloud
            .as_ref()
            .map(|cloud| {
                let bytes = read_regular(&cloud.runtime_credential_file, 65, true)?;
                let text = std::str::from_utf8(&bytes)
                    .map_err(|_| Error::Config("Cloud runtime credential"))?;
                let credential = text
                    .strip_suffix('\n')
                    .unwrap_or(text)
                    .to_owned()
                    .try_into()
                    .map_err(|_| Error::Config("Cloud runtime credential"))?;
                crate::cloud::Runtime::new(cloud.audience.clone(), credential)
                    .and_then(|runtime| match &cloud.provision_digest {
                        Some(digest) => runtime.provisioned(digest.clone()),
                        None => Ok(runtime),
                    })
                    .map(std::sync::Arc::new)
                    .map_err(|_| Error::Config("Cloud runtime credential"))
            })
            .transpose()
    }
    fn volume_identity(&self) -> Result<alt_json::Value> {
        Ok(alt_server_store::volume_identity(
            &self.instance,
            &self.signing_key()?,
        ))
    }
    pub(super) fn check_volume(&self) -> Result<()> {
        let marker: alt_json::Value = alt_json::from_slice(&read_regular(
            &self.bytes_directory.join("instance.json"),
            4096,
            true,
        )?)
        .map_err(|_| Error::Config("volume identity"))?;
        if marker != self.volume_identity()? {
            return Err(Error::Config(
                "volume belongs to another installation or receipt key",
            ));
        }
        Ok(())
    }
    /// The bytes of the instance, on the volume that is marked as its own.
    pub(super) fn bytes(&self) -> Result<ByteStore> {
        self.check_volume()?;
        Ok(ByteStore::of(
            &self.bytes_directory,
            self.volume_identity()?,
        )?)
    }
    pub fn factory(&self) -> Result<StoreFactory> {
        let bytes = self.bytes()?;
        Ok(StoreFactory {
            change_links: self
                .change_links
                .iter()
                .map(|c| c.load(self))
                .collect::<Result<Vec<_>>>()?
                .into(),
            cloud: self.cloud_runtime()?,
            database: self.database()?,
            bytes,
            instance: self.instance.clone(),
            signing_key: self.signing_key()?,
            limits: self.limits,
            connect_timeout: Duration::from_millis(self.http.database_connect_timeout_ms),
            statement_timeout: Duration::from_millis(self.http.database_statement_timeout_ms),
            gate: Default::default(),
            email_keys: self.email_key_state()?,
        })
    }
    pub fn browser_options(&self) -> Result<Option<crate::WebOptions>> {
        self.browser
            .as_ref()
            .map(|browser| {
                Ok(crate::WebOptions {
                    origin: alt_browser_auth::PublicOrigin::parse(&browser.public_origin)
                        .map_err(|_| Error::Config("browser origin"))?,
                    assets: crate::WebAssets::load(&browser.assets_directory)
                        .map_err(|_| Error::Config("workbench assets"))?,
                    session_ttl_ms: browser.session_ttl_ms,
                })
            })
            .transpose()
    }
}
