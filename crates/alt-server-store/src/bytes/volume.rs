//! The volume the bytes are on: whose it is, and whether it is there.
use super::*;
use alt_crypto::ed25519::SigningKey;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

const MARKER: &str = "instance.json";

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
        if self.marker().map_err(unread)? != **identity {
            return Err(Error::Unavailable(format!(
                "{MARKER} of the volume is that of another instance"
            )));
        }
        Ok(())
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
            let what = "storage directory type or permissions";
            return Err(Error::Unavailable(what.into()));
        }
        Ok(())
    }
}
/// What the marker did not read for, with what the system says where it was the
/// system: nothing there, no permission and no descriptor left are mended apart.
fn unread(error: Error) -> Error {
    let why = match error {
        Error::Io(error) => error.to_string(),
        error => error.to_string(),
    };
    Error::Unavailable(format!("{MARKER} of the volume does not read: {why}"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use alt_byte_segment::Input;

    #[test]
    fn why_the_marker_does_not_read_is_told_without_its_path() {
        let temp = alt_os::temp::tempdir().unwrap();
        let root = temp.path().join("bytes");
        ByteStore::open(&root).unwrap();
        let mut store = ByteStore::open(&root).unwrap();
        store.identity = Some(Arc::new(alt_json::json!({"version": 1})));
        let marker = root.join(MARKER);
        let told = || store.check_volume().unwrap_err().to_string();
        let system = |system: std::io::Error| {
            format!("storage unavailable: instance.json of the volume does not read: {system}")
        };
        assert_eq!(told(), system(File::open(&marker).unwrap_err()));
        std::os::unix::fs::symlink(&marker, &marker).unwrap();
        assert_eq!(told(), system(File::open(&marker).unwrap_err()));
        fs::remove_file(&marker).unwrap();
        // no permission, and no descriptor left
        for code in [13, 24] {
            let error = || std::io::Error::from_raw_os_error(code);
            assert_eq!(unread(error().into()).to_string(), system(error()));
        }
        fs::write(&marker, "{}").unwrap();
        let mode = |mode| fs::set_permissions(&marker, PermissionsExt::from_mode(mode));
        mode(0o644).unwrap();
        assert!(told().ends_with("volume identity file"), "{}", told());
        mode(0o600).unwrap();
        assert!(told().ends_with("that of another instance"), "{}", told());
        fs::write(&marker, "{\"version\":1}").unwrap();
        store.check_volume().unwrap();
    }

    /// Each way to write and to remove, with the directories of the volume there and
    /// its marker not.
    #[test]
    fn nothing_is_written_nor_held_for_removed_where_the_volume_is_not_there() {
        const ID: &str = "abcdefabcdefabcdefabcdefabcdefab";
        let temp = alt_os::temp::tempdir().unwrap();
        let root = temp.path().join("bytes");
        ByteStore::open(&root).unwrap();
        let identity = alt_json::json!({"version": 1});
        let marker = root.join(MARKER);
        let there = || {
            let mut options = OpenOptions::new();
            let mut file = (options
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&marker))
            .unwrap();
            file.write_all(&alt_json::to_vec(&identity).unwrap())
                .unwrap();
        };
        there();
        let store = ByteStore::of(&root, identity.clone()).unwrap();
        let scope = Scope {
            installation_id: "installation".into(),
            repository_instance_id: "repository".into(),
            recovery_epoch: 1,
        };
        let hash = alt_hash::blake3::hash(b"original");
        let digest = hash.to_hex().to_string();
        let gone = |result: Result<()>| matches!(result, Err(Error::Unavailable(_)));
        let one = || {
            store
                .put(&scope, &digest, 8, 8, &mut &b"original"[..])
                .map(drop)
        };
        let batch = || {
            let (digest, source) = (&*digest, &mut &b"original"[..]);
            let bytes = 8;
            let input = ByteInput {
                digest,
                bytes,
                source,
            };
            store.put_batch(&scope, &mut [input], 8).map(drop)
        };
        let segment = || {
            let (digest, source) = (*hash.as_bytes(), &mut &b"original"[..]);
            let bytes = 8;
            let input = Input {
                digest,
                bytes,
                source,
            };
            store.put_segment(&scope, ID, &mut [input]).map(drop)
        };
        let directory = store.repository(&scope).unwrap();
        let files = || fs::read_dir(&directory).unwrap().count();
        fs::remove_file(&marker).unwrap();
        assert!(gone(one()));
        assert!(gone(batch()));
        assert!(gone(segment()));
        assert_eq!(files(), 0);
        assert!(gone(store.remove(&scope, &digest)));
        assert!(gone(store.remove_segment(&scope, ID)));
        there();
        one().unwrap();
        batch().unwrap();
        segment().unwrap();
        assert_eq!(files(), 2);
        store.remove(&scope, &digest).unwrap();
        store.remove_segment(&scope, ID).unwrap();
        assert_eq!(files(), 0);
        // one that is gone already is removed
        store.remove(&scope, &digest).unwrap();
        store.remove_segment(&scope, ID).unwrap();
    }
}
