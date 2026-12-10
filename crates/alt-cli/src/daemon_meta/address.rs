//! Where the socket of a daemon is bound. Its name is `<alt-dir>/daemon.sock`
//! or one no longer beside it, and where the whole path of `daemon.sock`,
//! with the directories it lies in written out, fits in the address of a
//! local socket, each is bound at its name. Where it does not, each is
//! bound in a directory of this user's own under `/tmp` at a name made of
//! a hash of its path: the same for every process that names it, however
//! the path to the repository is written. Nothing else of the daemon is
//! kept there; its lock and its meta stay beside the name.

use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The bytes the path of a socket has room for in its address, the byte
/// that ends it among them.
const ROOM: usize = if cfg!(target_os = "linux") { 108 } else { 104 };

/// The longest name a socket of a daemon has in its directory.
const LONGEST: &str = "daemon.sock";

/// Where the socket named `sock` is, and the directory that holds it
/// where that is not beside the name. The names in one directory are all
/// bound beside themselves or none is, so that one is renamed to another.
fn of(sock: &Path) -> (PathBuf, Option<PathBuf>) {
    let (Some(dir), Some(name)) = (sock.parent(), sock.file_name()) else {
        return (sock.to_owned(), None);
    };
    // a directory that is not there is taken as written: nothing is bound in it
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
    let named = dir.join(name);
    if dir.join(LONGEST).as_os_str().len() < ROOM {
        return (named, None);
    }
    let hash = alt_hash::sha256::sha256(named.as_os_str().as_bytes());
    let hex: String = hash[..12].iter().map(|b| format!("{b:02x}")).collect();
    let dir = PathBuf::from(format!("/tmp/alt-{}", alt_os::sys::geteuid()));
    (dir.join(hex), Some(dir))
}

/// Where the socket named `sock` is to be reached. Refused where it lies
/// in a directory that is not this user's alone: what listens there may
/// be anyone's.
pub fn address(sock: &Path) -> io::Result<PathBuf> {
    let (at, dir) = of(sock);
    if let Some(dir) = dir {
        own_alone(&dir)?;
    }
    Ok(at)
}

/// [`address`], with the directory of this user's own made where it is not
/// there yet, for a daemon to bind its socket in.
pub fn made_room(sock: &Path) -> io::Result<PathBuf> {
    let (at, dir) = of(sock);
    if let Some(dir) = dir {
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => own_alone(&dir)?,
        }
    }
    Ok(at)
}

/// Whether `dir` is a directory, no link to one, that this user owns and
/// nobody else may enter or write in.
fn own_alone(dir: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(dir)?;
    let mode = meta.permissions().mode();
    if !meta.is_dir() || meta.uid() != alt_os::sys::geteuid() || mode & 0o077 != 0 {
        let why = format!("{} is not a directory of this user's alone", dir.display());
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, why));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_is_bound_at_its_name_where_that_has_room_and_else_by_a_hash() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let near = std::fs::canonicalize(tmp.path())
            .unwrap()
            .join("daemon.sock");
        assert!(near.as_os_str().len() < ROOM);
        assert_eq!(of(&near), (near.clone(), None));
        let deep = tmp.path().join("d".repeat(60)).join("e".repeat(60));
        std::fs::create_dir_all(&deep).unwrap();
        let (at, dir) = of(&deep.join("daemon.sock"));
        let short = PathBuf::from(format!("/tmp/alt-{}", alt_os::sys::geteuid()));
        assert_eq!(dir.as_deref(), Some(short.as_path()));
        assert_eq!(at.parent(), Some(short.as_path()));
        assert_eq!(at.file_name().unwrap().len(), 24);
        assert!(at.as_os_str().len() < ROOM);
        // the same however the way to it is written; another name, another place
        let link = tmp.path().join("l");
        std::os::unix::fs::symlink(&deep, &link).unwrap();
        assert_eq!(of(&link.join("daemon.sock")).0, at);
        assert_ne!(of(&deep.join("sk.1")).0, at);
    }

    #[test]
    fn a_directory_others_may_enter_or_that_is_a_link_is_not_this_users_alone() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let dir = tmp.path().join("own");
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        assert!(own_alone(&dir).is_ok());
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(own_alone(&link).is_err());
        for mode in [0o710, 0o701, 0o720] {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
            assert!(own_alone(&dir).is_err(), "{mode:o}");
        }
        let file = tmp.path().join("file");
        std::fs::write(&file, "").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(own_alone(&file).is_err());
    }
}
