//! The volume the bytes are on: whose it is, and whether it is there.
use super::*;
use alt_crypto::ed25519::SigningKey;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

const MARKER: &str = "instance.json";
const GONE: Error = Error::Unavailable("the volume of the instance is not there");

/// What the marker at the root of the volume of an instance says.
pub fn volume_identity(spec: &crate::InstanceSpec, key: &SigningKey) -> alt_json::Value {
    let key = alt_hash::blake3::hash(key.verifying_key().as_bytes());
    identity(spec, &key.to_hex())
}
fn identity(spec: &crate::InstanceSpec, key_id: &str) -> alt_json::Value {
    alt_json::json!({"version":1,"installation_id":spec.installation_id,
        "workspace_id":spec.workspace_id,"deployment_mode":spec.deployment_mode,"receipt_key_id":key_id})
}

/// Capacity of the byte-store filesystem, which can be shared with other data.
#[derive(Clone, Copy, Debug)]
pub struct VolumeCapacity {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

impl ByteStore {
    /// The parent is provisioned by the operator. New directories are private;
    /// symlinks or non-directories at storage-owned components are rejected.
    /// Nobody knows yet whose volume this is: see [`Self::of`] for one that is made.
    pub fn open(root: &Path) -> Result<Self> {
        let store = Self {
            root: root.to_path_buf(),
            identity: None,
            pack_compress: None,
        };
        store.directory(root)?;
        Ok(store)
    }
    /// The volume at `root` whose marker says `identity`. Where it is taken away, or
    /// another is in its place, nothing is written there and nothing is held for lost.
    pub fn of(root: &Path, identity: alt_json::Value) -> Result<Self> {
        let store = Self {
            root: root.to_path_buf(),
            identity: Some(Arc::new(identity)),
            pack_compress: None,
        };
        store.check_volume()?;
        store.directory(root)?;
        Ok(store)
    }
    /// That the volume is there, and the one it was opened as.
    pub(crate) fn check_volume(&self) -> Result<()> {
        let Some(identity) = &self.identity else {
            return Ok(());
        };
        match self.marker() {
            Ok(marker) if marker == **identity => Ok(()),
            _ => Err(GONE),
        }
    }
    fn marker(&self) -> Result<alt_json::Value> {
        let mut marker = OpenOptions::new()
            .read(true)
            .custom_flags(alt_os::sys::O_NOFOLLOW | alt_os::sys::O_CLOEXEC)
            .open(self.root.join(MARKER))?;
        let meta = marker.metadata()?;
        if !meta.is_file() || meta.len() > 4096 || meta.permissions().mode() & 0o077 != 0 {
            return Err(Error::Integrity("volume identity file"));
        }
        let mut bytes = Vec::new();
        Read::by_ref(&mut marker)
            .take(4097)
            .read_to_end(&mut bytes)?;
        Ok(alt_json::from_slice(&bytes)?)
    }
    /// Read through a directory descriptor so replacing the final component by
    /// a symlink cannot redirect this observation to an unrelated volume.
    pub fn capacity(&self) -> Result<VolumeCapacity> {
        use std::os::fd::AsRawFd;
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(
                alt_os::sys::O_NOFOLLOW | alt_os::sys::O_DIRECTORY | alt_os::sys::O_CLOEXEC,
            )
            .open(&self.root)?;
        let mut value = std::mem::MaybeUninit::<alt_os::sys::statvfs>::uninit();
        // SAFETY: fstatvfs initializes the pointed-to structure on success; the
        // descriptor is owned and remains open through this call.
        if unsafe { alt_os::sys::fstatvfs(directory.as_raw_fd(), value.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: the successful call above initialized every output field.
        let value = unsafe { value.assume_init() };
        let scale = |blocks| {
            u64::try_from((value.f_frsize as u128) * blocks)
                .map_err(|_| Error::Limit("volume capacity"))
        };
        let total_bytes = scale(value.f_blocks as u128)?;
        let available_bytes = scale(value.f_bavail as u128)?;
        if available_bytes > total_bytes {
            return Err(Error::Integrity("volume capacity"));
        }
        Ok(VolumeCapacity {
            total_bytes,
            available_bytes,
        })
    }
    /// Probe only service-owned temporary data, after checking the mounted
    /// volume marker. Missing or replaced volumes never become ready.
    pub(crate) fn readiness(&self, spec: &crate::InstanceSpec, key_id: &str) -> Result<()> {
        if self.marker()? != identity(spec, key_id) {
            return Err(Error::Integrity("volume identity"));
        }
        let mut probe = alt_os::temp::NamedTempFile::new_in(&self.root)?;
        let mut random = [0u8; 32];
        alt_os::random::fill(&mut random)?;
        probe.write_all(&random)?;
        probe.as_file().sync_all()?;
        File::open(&self.root)?.sync_all()?;
        let actual = fs::read(probe.path())?;
        if actual != random {
            return Err(Error::Integrity("storage readiness"));
        }
        probe.close()?;
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }
    /// Makes the directory at `path` where there is none, on the volume of the
    /// instance only: what is written where it was mounted is hidden once it is again.
    pub(super) fn directory(&self, path: &Path) -> Result<()> {
        let found = match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.check_volume()?;
                made(path)?;
                fs::symlink_metadata(path)
            }
            found => found,
        }?;
        if !found.is_dir() || found.permissions().mode() & 0o022 != 0 {
            return Err(Error::Unavailable("storage directory type or permissions"));
        }
        Ok(())
    }
}
fn made(path: &Path) -> Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {
            File::open(path)?.sync_all()?;
            if let Some(parent) = path.parent() {
                File::open(parent)?.sync_all()?;
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.into()),
    }
}
