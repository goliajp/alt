//! Explicit Cloud initialization from a frozen regional specification. Every
//! local artifact is durable before the database transaction; retries compare
//! the original intent and never generate another identity or key.
use super::*;
use alt_json_serde::Serde;
use golia_platform_contract::{Product, lifecycle::ProvisionSpec};
use std::{
    fs::OpenOptions,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
};

fn ensure(path: &Path, bytes: &[u8]) -> Result<()> {
    if path.symlink_metadata().is_ok() {
        if read_regular(path, bytes.len(), true)? != bytes {
            return Err(Error::Config(
                "provision artifact differs from persisted intent",
            ));
        }
        Ok(())
    } else {
        create_private(path, bytes)
    }
}

/// The lock of an initialization, let go of by unlocking it where this
/// is dropped: closed alone, it would stay held for as long as a child
/// another thread makes at that moment has it open.
struct Initializing(std::fs::File);

impl Initializing {
    fn begin(directory: &std::path::Path) -> Result<Self> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(alt_os::sys::O_NOFOLLOW | alt_os::sys::O_CLOEXEC)
            .open(directory.join("initialize.lock"))
            .map_err(|_| Error::File)?;
        lock.try_lock()
            .map_err(|_| Error::Config("initialization already running"))?;
        Ok(Initializing(lock))
    }
}

impl Drop for Initializing {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub fn initialize(
    spec_path: &Path,
    directory: &Path,
    assets: &Path,
    listen: SocketAddr,
    database_environment: &str,
) -> Result<Config> {
    let Serde(spec): Serde<ProvisionSpec> =
        alt_json::from_slice(&read_regular(spec_path, 16384, true)?)
            .map_err(|_| Error::Config("provision specification"))?;
    spec.validate()
        .map_err(|_| Error::Config("provision specification"))?;
    if spec.audience.product != Product::Alt {
        return Err(Error::Config("initial Alt generation required"));
    }
    let meta = directory.symlink_metadata().map_err(|_| Error::File)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err(Error::Config(
            "private existing provision directory required",
        ));
    }
    let directory = directory.canonicalize().map_err(|_| Error::File)?;
    if spec.audience.generation.0 != 1 {
        // A restored generation may only open a completed recovery; it must
        // never take the initialization path on an empty or partial database.
        let Serde(recovery): Serde<golia_platform_contract::lifecycle::RecoverySpec> =
            alt_json::from_slice(&read_regular(
                &directory.join("recovery.json"),
                65536,
                true,
            )?)
            .map_err(|_| Error::Config("recovery intent"))?;
        recovery
            .validate()
            .map_err(|_| Error::Config("recovery intent"))?;
        if recovery.target.digest().map_err(|_| Error::File)?
            != spec.digest().map_err(|_| Error::File)?
        {
            return Err(Error::Config("recovery target changed"));
        }
        let config = configuration(&spec, &directory, assets, listen, database_environment)?;
        verify_artifacts(&config, &spec, &directory)?;
        config
            .open()?
            .check_restored_backup(&recovery.backup.manifest_digest)?;
        return Ok(config);
    }
    let intent = directory.join("provision.json");
    if !begun::there(&intent)? {
        // before anything is written
        let config = configuration(&spec, &directory, assets, listen, database_environment)?;
        config.not_begun(&intent)?;
    }
    let _initializing = Initializing::begin(&directory)?;
    if intent.symlink_metadata().is_err() {
        for entry in std::fs::read_dir(&directory).map_err(|_| Error::File)? {
            if entry.map_err(|_| Error::File)?.file_name() != "initialize.lock" {
                return Err(Error::Config("initial provision directory must be empty"));
            }
        }
    }
    let config = configuration(&spec, &directory, assets, listen, database_environment)?;
    ensure(
        &intent,
        &alt_json::to_vec(&Serde(&spec)).map_err(|_| Error::Config("provision encoding"))?,
    )?;
    let mut signing = [0u8; 32];
    for (index, byte) in signing.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&spec.data_key.expose()[index * 2..index * 2 + 2], 16)
            .map_err(|_| Error::Config("provision key"))?;
    }
    ensure(&config.receipt_key_file, &signing)?;
    ensure(
        &directory.join("runtime.key"),
        spec.runtime_key.expose().as_bytes(),
    )?;
    ensure(
        &directory.join("config.json"),
        &alt_json::to_vec_pretty(&config).map_err(|_| Error::Config("provision configuration"))?,
    )?;
    config.initialize(true)?;
    Ok(config)
}

fn configuration(
    spec: &ProvisionSpec,
    directory: &Path,
    assets: &Path,
    listen: SocketAddr,
    database_environment: &str,
) -> Result<Config> {
    let mut config: Config = alt_json::from_str(include_str!("../../example-config.json"))
        .map_err(|_| Error::Config("packaged Cloud defaults"))?;
    // Older frozen provisioning intents predate portable transfer. Restarting
    // one must preserve its opt-out and exact config bytes. Other saved fields
    // still have to match the specification through ensure/verify_artifacts.
    let saved = directory.join("config.json");
    if saved.symlink_metadata().is_ok() {
        let prior: Config = alt_json::from_slice(&read_regular(&saved, 65536, true)?)
            .map_err(|_| Error::Config("saved provision configuration"))?;
        if prior.portable.is_none() {
            config.portable = None;
        }
    }
    config.instance = InstanceSpec {
        installation_id: spec.audience.installation_id.as_str().into(),
        workspace_id: spec.audience.workspace_id.as_str().into(),
        runtime_generation: spec.audience.generation.0,
        deployment_mode: alt_remote_protocol::DeploymentMode::Cloud,
    };
    config.cloud = Some(CloudConfig {
        audience: spec.audience.clone(),
        runtime_credential_file: directory.join("runtime.key"),
        provision_digest: Some(
            spec.digest()
                .map_err(|_| Error::Config("provision digest"))?,
        ),
    });
    config.browser = Some(BrowserConfig {
        public_origin: spec.audience.origin.as_str().into(),
        assets_directory: assets.canonicalize().map_err(|_| Error::File)?,
        session_ttl_ms: 8 * 3_600_000,
    });
    config.listen = listen;
    config.database_environment = database_environment.into();
    config.bytes_directory = directory.join("bytes");
    config.receipt_key_file = directory.join("receipt.key");
    config.validate()?;
    // Validate the explicit local DSN before writing intent; no connection yet.
    config.database()?;
    Ok(config)
}

fn verify_artifacts(config: &Config, spec: &ProvisionSpec, directory: &Path) -> Result<()> {
    let saved = read_regular(&directory.join("config.json"), 65536, true)?;
    let key = read_regular(&directory.join("runtime.key"), 64, true)?;
    if saved != alt_json::to_vec_pretty(config).map_err(|_| Error::File)?
        || key != spec.runtime_key.expose().as_bytes()
    {
        return Err(Error::Config("recovery configuration changed"));
    }
    Ok(())
}

/// Prepare only the immutable destination intent. The existing backup operator
/// owns archive verification, restoration, generation transition and its receipt.
pub fn prepare_recovery(
    spec: &golia_platform_contract::lifecycle::RecoverySpec,
    directory: &Path,
    assets: &Path,
    listen: SocketAddr,
    database_environment: &str,
) -> Result<Config> {
    spec.validate()
        .map_err(|_| Error::Config("recovery specification"))?;
    let meta = directory.symlink_metadata().map_err(|_| Error::File)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err(Error::Config("private recovery directory required"));
    }
    let directory = directory.canonicalize().map_err(|_| Error::File)?;
    let intent = directory.join("recovery.json");
    if intent.symlink_metadata().is_err()
        && std::fs::read_dir(&directory)
            .map_err(|_| Error::File)?
            .next()
            .is_some()
    {
        return Err(Error::Config("initial recovery directory must be empty"));
    }
    let config = configuration(
        &spec.target,
        &directory,
        assets,
        listen,
        database_environment,
    )?;
    ensure(
        &intent,
        &alt_json::to_vec(&Serde(spec)).map_err(|_| Error::File)?,
    )?;
    ensure(
        &directory.join("provision.json"),
        &alt_json::to_vec(&Serde(&spec.target)).map_err(|_| Error::File)?,
    )?;
    ensure(
        &directory.join("runtime.key"),
        spec.target.runtime_key.expose().as_bytes(),
    )?;
    ensure(
        &directory.join("config.json"),
        &alt_json::to_vec_pretty(&config).map_err(|_| Error::File)?,
    )?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::Initializing;

    /// Takes the lock of an initialization and lets go of it, again and
    /// again, while other threads make children. Run by the test beneath
    /// it in a process of its own: the children would hold for a moment
    /// whatever the tests beside it have open.
    #[test]
    #[ignore = "run by the test beneath it, in a process of its own"]
    fn locks_let_go_beside_children_being_made() {
        use std::sync::atomic::{AtomicBool, Ordering};
        if std::env::var_os("ALT_LOCK_WINDOW").is_none() {
            return;
        }
        let dir = alt_os::temp::tempdir().unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    while !done.load(Ordering::Relaxed) {
                        alt_os::process::Command::new("true").status().unwrap();
                    }
                });
            }
            let all = (0..3000).all(|_| Initializing::begin(dir.path()).is_ok());
            done.store(true, Ordering::Relaxed);
            assert!(all, "the lock was found held while nobody held it");
        });
    }

    #[test]
    fn the_lock_of_an_initialization_is_free_at_once_while_children_are_being_made() {
        let mut alone = alt_os::process::Command::new(std::env::current_exe().unwrap());
        let named = "operator::provision::tests::locks_let_go_beside_children_being_made";
        alone.args(["--ignored", "--exact", named]);
        let out = alone.env("ALT_LOCK_WINDOW", "1").output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
    }
}
