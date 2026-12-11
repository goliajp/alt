//! Where the socket of a daemon is bound. Its name is `<alt-dir>/daemon.sock`
//! or one no longer beside it, and where the whole path of `daemon.sock`,
//! with the directories it lies in written out, fits in the address of a
//! local socket, each is bound at its name. Where it does not, each is
//! bound by the same name in a directory of its own, named by a hash of
//! the path of its directory, in one of this user's own under `/tmp`: the
//! same for every process that names it, however the path to the
//! repository is written. Nothing else of the daemon is kept there; its
//! lock and its meta stay beside the name.
//!
//! The directory of its own also says, in `at`, which directory it stands
//! for. A daemon killed outright leaves its socket there, which the next
//! command of its repository takes away; where the repository has gone
//! too, the next daemon to make room for its own takes the directory away.
//! It does so holding `lock` in the directory of all of them, which one
//! that makes room holds too: a repository made again at the path, whose
//! daemon makes room meanwhile, finds the directory gone and makes it anew.

use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The bytes the path of a socket has room for in its address, the byte
/// that ends it among them.
const ROOM: usize = if cfg!(target_os = "linux") { 108 } else { 104 };

/// The longest name a socket of a daemon has in its directory.
const LONGEST: &str = "daemon.sock";

/// The file in a directory of its own that names the directory it stands for.
const AT: &str = "at";

/// The file in the directory of all repositories that one making room holds
/// locked.
const LOCK: &str = "lock";

/// Where a socket is bound away from its name.
#[derive(Debug, PartialEq)]
struct Away {
    /// The directory of this user's own that holds those of all repositories.
    base: PathBuf,
    /// The one of the repository, in `base`.
    own: PathBuf,
    /// The directory of the name, written out, that `own` stands for.
    stands_for: PathBuf,
}

/// The directory of this user's own under `/tmp`.
fn base() -> PathBuf {
    PathBuf::from(format!("/tmp/alt-{}", alt_os::sys::geteuid()))
}

/// Where the socket named `sock` is, and where it is not beside the name,
/// the directories that hold it. The names in one directory are all bound
/// beside themselves or none is, so that one is renamed to another.
fn of(sock: &Path) -> (PathBuf, Option<Away>) {
    of_in(sock, &base())
}

/// [`of`], with the directories of all repositories in `base`.
fn of_in(sock: &Path, base: &Path) -> (PathBuf, Option<Away>) {
    let (Some(dir), Some(name)) = (sock.parent(), sock.file_name()) else {
        return (sock.to_owned(), None);
    };
    // a directory that is not there is taken as written: nothing is bound in it
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
    if dir.join(LONGEST).as_os_str().len() < ROOM {
        return (dir.join(name), None);
    }
    let hash = alt_hash::sha256::sha256(dir.as_os_str().as_bytes());
    let hex: String = hash[..12].iter().map(|b| format!("{b:02x}")).collect();
    let own = base.join(hex);
    let away = Away {
        base: base.to_owned(),
        own: own.clone(),
        stands_for: dir,
    };
    (own.join(name), Some(away))
}

/// Where the socket named `sock` is to be reached. Refused where it lies
/// in a directory that is not this user's alone: what listens there may
/// be anyone's.
pub fn address(sock: &Path) -> io::Result<PathBuf> {
    address_in(sock, &base())
}

/// [`address`], with the directories of all repositories in `base`.
fn address_in(sock: &Path, base: &Path) -> io::Result<PathBuf> {
    let (at, away) = of_in(sock, base);
    if let Some(away) = away {
        own_alone(&away.base)?;
    }
    Ok(at)
}

/// Whether no daemon is to be bound for `sock`: its socket would be in a
/// directory that is not this user's alone, or in one that is not there
/// and cannot be made, `/tmp` being closed to this user.
pub fn refused(sock: &Path) -> bool {
    match address(sock) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => !tmp_open(),
        Err(e) => e.kind() == io::ErrorKind::PermissionDenied,
        Ok(_) => false,
    }
}

/// Whether this user may make a directory in `/tmp`.
fn tmp_open() -> bool {
    // SAFETY: the path is a NUL-terminated string that outlives the call
    unsafe { alt_os::sys::access(c"/tmp".as_ptr(), alt_os::sys::W_OK) == 0 }
}

/// [`address`], with the directories that hold it made where they are not
/// there yet, for a daemon to bind its socket in. Those of repositories
/// that have gone are taken away first.
pub fn made_room(sock: &Path) -> io::Result<PathBuf> {
    made_room_in(sock, &base())
}

/// [`made_room`], with the directories of all repositories in `base`.
fn made_room_in(sock: &Path, base: &Path) -> io::Result<PathBuf> {
    let (at, away) = of_in(sock, base);
    let Some(away) = away else {
        return Ok(at);
    };
    made_alone(&away.base)?;
    #[cfg(test)]
    tests::paused(&away.base, "locking");
    let lock = std::fs::File::create(away.base.join(LOCK))?;
    alt_os::lock::acquire(&lock, alt_os::lock::Mode::Exclusive)?;
    clear_gone(&away.base);
    made_alone(&away.own)?;
    if !away.own.join(AT).exists() {
        // written whole before it is there, for one that clears to read
        let part = away.own.join(format!("{AT}.{}", std::process::id()));
        std::fs::write(&part, away.stands_for.as_os_str().as_bytes())?;
        std::fs::rename(&part, away.own.join(AT))?;
    }
    Ok(at)
}

/// Whether the socket named `sock` is bound away from its name.
pub(super) fn away(sock: &Path) -> bool {
    of(sock).1.is_some()
}

/// The device and the inode of a file.
pub(super) type Bound = (u64, u64);

/// What a socket file at `at` is, where there is one.
pub(super) fn bound(at: &Path) -> io::Result<Bound> {
    let meta = std::fs::symlink_metadata(at)?;
    Ok((meta.dev(), meta.ino()))
}

/// Takes away the socket named `sock`, and where it is bound away from
/// its name, the directory of its own once nothing else is in it: only
/// by one that holds the lock beside `sock`, so that no daemon is
/// binding in it meanwhile.
pub(super) fn take_away(sock: &Path) {
    take_away_in(sock, &base())
}

/// [`take_away`], with the directories of all repositories in `base`.
fn take_away_in(sock: &Path, base: &Path) {
    let (at, away) = of_in(sock, base);
    if away.is_some() && address_in(sock, base).is_err() {
        return;
    }
    let _ = std::fs::remove_file(&at);
    let Some(away) = away else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&away.own) else {
        return;
    };
    // one with more in it keeps its `at`, for it to be cleared once its repository has gone
    if entries.flatten().all(|entry| entry.file_name() == AT) {
        let _ = std::fs::remove_file(away.own.join(AT));
        let _ = std::fs::remove_dir(&away.own);
    }
}

/// Takes away what a daemon that ends put at the place of `sock`, its
/// socket being `own` and its lock held on `lock`: nothing once another
/// socket is there. The place may be another's by then, where its
/// repository went and another came to be at the same path, whose daemon
/// takes the lock beside `sock` before it makes room in the directory and
/// binds there: the directory goes only while that lock is not another's.
pub(super) fn left(sock: &Path, own: Bound, lock: &std::fs::File) {
    left_in(sock, own, lock, &base())
}

/// [`left`], with the directories of all repositories in `base`.
fn left_in(sock: &Path, own: Bound, lock: &std::fs::File, base: &Path) {
    let at = of_in(sock, base).0;
    if bound(&at).ok() != Some(own) {
        return;
    }
    let held = lock.metadata().map(|meta| (meta.dev(), meta.ino()));
    match bound(&super::owned::lock_of(sock)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => take_away_in(sock, base),
        Ok(beside) if held.is_ok_and(|held| held == beside) => take_away_in(sock, base),
        _ => {
            let _ = std::fs::remove_file(&at);
        }
    }
}

/// Takes away the directories in `base` of repositories that are no longer
/// there, with what their daemons left in them: only by one that holds the
/// lock in `base`, so that none makes room in a directory between it being
/// found gone and taken away.
fn clear_gone(base: &Path) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let own = entry.path();
        let Ok(stands_for) = std::fs::read(own.join(AT)) else {
            continue;
        };
        let stands_for = Path::new(std::ffi::OsStr::from_bytes(&stands_for));
        let gone = std::fs::symlink_metadata(stands_for)
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
        if gone {
            #[cfg(test)]
            tests::paused(base, "judged");
            let _ = std::fs::remove_dir_all(&own);
        }
    }
}

/// `dir` made, where it is not there, for this user alone.
fn made_alone(dir: &Path) -> io::Result<()> {
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(e),
        _ => own_alone(dir),
    }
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
    use std::sync::{Mutex, mpsc};

    type Pause = Box<dyn FnOnce() + Send>;

    /// What a test asked to be done at a point of what is done in a base.
    static PAUSES: Mutex<Vec<(PathBuf, &str, Pause)>> = Mutex::new(Vec::new());

    /// Does, once, what a test asked to be done at the point `name` of what
    /// is done in `base`.
    pub(super) fn paused(base: &Path, name: &str) {
        let mut pauses = PAUSES.lock().unwrap();
        let Some(at) = pauses.iter().position(|(b, n, _)| b == base && *n == name) else {
            return;
        };
        let (_, _, pause) = pauses.remove(at);
        drop(pauses);
        pause();
    }

    /// Has `pause` done at the point `name` of what is done in `base`.
    fn on(base: &Path, name: &'static str, pause: impl FnOnce() + Send + 'static) {
        let pause: Pause = Box::new(pause);
        PAUSES.lock().unwrap().push((base.to_owned(), name, pause));
    }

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
        let (at, away) = of(&deep.join("daemon.sock"));
        let away = away.unwrap();
        assert_eq!(away.base, base());
        assert_eq!(away.own.parent(), Some(base().as_path()));
        assert_eq!(away.own.file_name().unwrap().len(), 24);
        assert_eq!(away.stands_for, std::fs::canonicalize(&deep).unwrap());
        assert_eq!(at, away.own.join("daemon.sock"));
        assert!(away.own.join("sk.4294967295").as_os_str().len() < ROOM);
        // the same however the way to it is written; another name beside it
        let link = tmp.path().join("l");
        std::os::unix::fs::symlink(&deep, &link).unwrap();
        assert_eq!(of(&link.join("daemon.sock")).0, at);
        assert_eq!(of(&deep.join("sk.1")).0, away.own.join("sk.1"));
    }

    #[test]
    fn a_directory_others_may_enter_or_that_is_a_link_is_not_this_users_alone() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let dir = tmp.path().join("own");
        made_alone(&dir).unwrap();
        made_alone(&dir).unwrap();
        assert!(own_alone(&dir).is_ok());
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(own_alone(&link).is_err());
        assert!(made_alone(&link).is_err());
        for mode in [0o710, 0o701, 0o720] {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
            assert!(own_alone(&dir).is_err(), "{mode:o}");
        }
        let file = tmp.path().join("file");
        std::fs::write(&file, "").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(own_alone(&file).is_err());
    }

    #[test]
    fn the_directories_of_repositories_that_have_gone_are_cleared_and_no_other() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let base = tmp.path().join("base");
        made_alone(&base).unwrap();
        let there = tmp.path().join("there");
        std::fs::create_dir(&there).unwrap();
        let own = |name: &str, at: Option<&Path>| {
            let own = base.join(name);
            made_alone(&own).unwrap();
            std::fs::write(own.join("daemon.sock"), "").unwrap();
            if let Some(at) = at {
                std::fs::write(own.join(AT), at.as_os_str().as_bytes()).unwrap();
            }
            own
        };
        let kept = own("kept", Some(&there));
        let gone = own("gone", Some(&tmp.path().join("gone")));
        let unsaid = own("unsaid", None);
        clear_gone(&base);
        assert!(kept.join("daemon.sock").exists());
        assert!(!gone.exists());
        assert!(unsaid.join("daemon.sock").exists());
    }

    #[test]
    fn a_socket_bound_away_is_taken_away_with_its_directory_once_that_is_empty() {
        let tmp = alt_os::temp::tempdir().unwrap();
        // one of its own: another clears a directory whose repository is not there
        let base = tmp.path().join("base");
        // written out, as a daemon names its socket
        let top = std::fs::canonicalize(tmp.path())
            .unwrap()
            .join("d".repeat(60));
        let deep = top.join("e".repeat(60));
        std::fs::create_dir_all(&deep).unwrap();
        let sock = deep.join("daemon.sock");
        let bound = made_room_in(&sock, &base).unwrap();
        let own = bound.parent().unwrap().to_owned();
        assert_eq!(
            std::fs::read(own.join(AT)).unwrap(),
            std::fs::canonicalize(&deep).unwrap().as_os_str().as_bytes()
        );
        std::fs::write(&bound, "").unwrap();
        let other = made_room_in(&deep.join("sk.1"), &base).unwrap();
        std::fs::write(&other, "").unwrap();
        take_away_in(&sock, &base);
        assert!(!bound.exists() && own.join(AT).exists());
        std::fs::remove_file(&other).unwrap();
        // once the repository has gone, as a daemon that ends by itself
        std::fs::write(&bound, "").unwrap();
        std::fs::remove_dir_all(&top).unwrap();
        take_away_in(&sock, &base);
        assert!(!own.exists());
    }

    #[test]
    fn a_daemon_that_ends_takes_away_only_what_is_still_its_own() {
        let tmp = alt_os::temp::tempdir().unwrap();
        // one of its own: another clears a directory whose repository is not there
        let base = tmp.path().join("base");
        let top = std::fs::canonicalize(tmp.path())
            .unwrap()
            .join("d".repeat(60));
        let deep = top.join("e".repeat(60));
        std::fs::create_dir_all(&deep).unwrap();
        let sock = deep.join("daemon.sock");
        let beside = super::super::owned::lock_of(&sock);
        let lock = std::fs::File::create(&beside).unwrap();
        let at = made_room_in(&sock, &base).unwrap();
        let own = at.parent().unwrap().to_owned();
        std::fs::write(&at, "").unwrap();
        let first = bound(&at).unwrap();
        // another socket put in its place since, by a rename as a daemon
        // puts it, which leaves no number of a file free to be taken again
        let other = own.join("sk.1");
        std::fs::write(&other, "").unwrap();
        std::fs::rename(&other, &at).unwrap();
        left_in(&sock, first, &lock, &base);
        assert!(at.exists() && own.join(AT).exists());
        // the repository made again at the same path, whose daemon holds
        // the lock beside it and is about to bind
        let second = bound(&at).unwrap();
        std::fs::remove_dir_all(&top).unwrap();
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::File::create(&beside).unwrap();
        left_in(&sock, second, &lock, &base);
        assert!(!at.exists() && own.join(AT).exists());
        // its own repository still there
        std::fs::write(&at, "").unwrap();
        let third = bound(&at).unwrap();
        left_in(&sock, third, &std::fs::File::open(&beside).unwrap(), &base);
        assert!(!own.exists());
    }

    /// A daemon finds the directory of a repository that has gone and stops
    /// before it takes it away. The repository is made again meanwhile, and
    /// its daemon makes room and binds: it does so only once the directory
    /// is taken away, and its socket stays.
    #[test]
    fn a_directory_found_gone_is_not_taken_away_from_a_daemon_that_made_room_since() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let base = tmp.path().join("base");
        let top = std::fs::canonicalize(tmp.path())
            .unwrap()
            .join("d".repeat(60));
        let again = top.join("a".repeat(60));
        let clearing = top.join("c".repeat(60));
        std::fs::create_dir_all(&again).unwrap();
        std::fs::create_dir_all(&clearing).unwrap();
        let sock = again.join("daemon.sock");
        let at = made_room_in(&sock, &base).unwrap();
        std::fs::remove_dir_all(&again).unwrap();
        let (handed, hand) = mpsc::channel();
        let (b, s) = (base.clone(), sock.clone());
        on(&base, "judged", move || {
            std::fs::create_dir_all(s.parent().unwrap()).unwrap();
            let (told, heard) = mpsc::channel();
            let waits = told.clone();
            on(&b, "locking", move || {
                waits.send("waits for the lock").unwrap()
            });
            let made = std::thread::spawn(move || {
                let at = made_room_in(&s, &b).unwrap();
                std::fs::write(at, "").unwrap();
                let _ = told.send("bound");
            });
            // the other daemon waits for the lock, or has bound its socket
            heard.recv().unwrap();
            handed.send(made).unwrap();
        });
        made_room_in(&clearing.join("daemon.sock"), &base).unwrap();
        hand.recv().unwrap().join().unwrap();
        assert!(
            at.exists(),
            "the socket of a daemon that made room was taken away"
        );
        assert_eq!(
            std::fs::read(at.parent().unwrap().join(AT)).unwrap(),
            again.as_os_str().as_bytes()
        );
    }
}
