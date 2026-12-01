//! Writing a snapshot's file. What a snapshot says and did not learn
//! itself it took over from the file it was read from, and the file may
//! have been corrected since: a snapshot is written only over the file
//! it took that from, as that file was. One read from a file another
//! process wrote in the meantime is not written, and what it learned is
//! learned again by the next scan. The file is told from another by what
//! it holds: a file written anew can have the inode and the length of
//! the one before it.

use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::Snapshot;
use super::file::{CHECKSUM, Origin};

/// What tells a snapshot's file, as it was read or left, from what any
/// process made of it since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Mark {
    dev: u64,
    ino: u64,
    /// the length of the whole part
    whole: u64,
    len: u64,
    /// of the checksum the whole part ends in and all that follows it:
    /// the one says what the whole part holds, the rest is the records
    sum: [u8; CHECKSUM],
}

impl Mark {
    /// The mark of the file `meta` is of, whose whole part ends in the
    /// checksum `ends` and is followed by `tail`.
    pub(super) fn of(meta: &std::fs::Metadata, whole: usize, ends: &[u8], tail: &[u8]) -> Mark {
        Mark {
            dev: meta.dev(),
            ino: meta.ino(),
            whole: whole as u64,
            len: meta.len(),
            sum: *alt_hash::blake3::hash(&[ends, tail].concat()).as_bytes(),
        }
    }

    /// The mark of `file`, whose whole part is `whole` bytes of its `len`.
    fn read(file: &File, whole: u64, len: u64) -> std::io::Result<Mark> {
        let from = whole - CHECKSUM as u64;
        let mut held = vec![0; (len - from) as usize];
        file.read_exact_at(&mut held, from)?;
        let (ends, tail) = held.split_at(CHECKSUM);
        Ok(Mark::of(&file.metadata()?, whole as usize, ends, tail))
    }

    /// Whether `file` is the one this is the mark of, as it was.
    fn holds(&self, file: &File) -> std::io::Result<bool> {
        let meta = file.metadata()?;
        if (meta.dev(), meta.ino(), meta.len()) != (self.dev, self.ino, self.len) {
            return Ok(false);
        }
        Ok(Mark::read(file, self.whole, self.len)? == *self)
    }
}

/// How long a save that waits sleeps before it tries the lock again.
const TRIES_EVERY: Duration = Duration::from_millis(5);

/// Why a snapshot was not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsaved {
    /// another process wrote the file after this was read from it
    Written,
    /// another process held the lock for as long as this waited: the one
    /// of this id, where the lock file names one
    Held(Option<u32>),
}

impl std::fmt::Display for Unsaved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unsaved::Written => f.write_str("another alt command wrote it meanwhile"),
            Unsaved::Held(Some(pid)) => write!(f, "process {pid} holds the lock on it"),
            Unsaved::Held(None) => f.write_str("another process holds the lock on it"),
        }
    }
}

/// The lock on a snapshot's file, held until this is dropped.
pub struct Locked {
    file: File,
}

impl Drop for Locked {
    fn drop(&mut self) {
        // a child made at this moment has the file open too for a while:
        // closing it would leave the lock held until the child lets go
        let _ = alt_os::lock::release(&self.file);
    }
}

/// The lock file of the snapshot at `path`: beside it, since a snapshot
/// written whole is another file under the same name.
fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// The process the lock file says holds it.
fn holder(lock: &File) -> Option<u32> {
    let mut named = [0; 16];
    let len = lock.read_at(&mut named, 0).ok()?;
    std::str::from_utf8(&named[..len]).ok()?.trim().parse().ok()
}

/// The lock on the snapshot at `path`, which lasts while the returned
/// file is open: no other process writes a snapshot there meanwhile. It
/// is not waited for longer than `upto`: a process that holds it may be
/// stopped. The lock file names the process that holds it, for one that
/// did not get it to say.
fn locked(path: &Path, upto: Duration) -> std::io::Result<Result<Locked, Unsaved>> {
    let path = lock_path(path);
    let until = Instant::now() + upto;
    loop {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        let locked = Locked { file };
        let file = &locked.file;
        match alt_os::sys::flock(file, alt_os::sys::LOCK_EX | alt_os::sys::LOCK_NB) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= until {
                    return Ok(Err(Unsaved::Held(holder(file))));
                }
                std::thread::sleep(TRIES_EVERY);
                continue;
            }
            Err(e) => return Err(e),
        }
        // a lock file removed meanwhile is no lock another process sees
        let held = file.metadata()?;
        match std::fs::metadata(&path) {
            Ok(named) if (named.dev(), named.ino()) == (held.dev(), held.ino()) => {
                file.write_all_at(format!("{:<15}\n", std::process::id()).as_bytes(), 0)?;
                return Ok(Ok(locked));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
}

/// The file at `path` to read and to write, where there is one.
fn opened(path: &Path) -> std::io::Result<Option<File>> {
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
    {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Snapshot {
    /// Takes back the stat of every entry, and with them all that this
    /// took over from the file it was read from: what it says of a file
    /// from here on it learned itself, and it is written whole whatever
    /// has become of that file.
    pub fn forget_stats(&mut self) {
        for entry in &mut self.entries {
            entry.stat = None;
        }
        self.changed = true;
        self.origin = None;
        self.read_as = None;
        self.noted.clear();
    }

    /// [`save_within`](Self::save_within) that does not wait: a snapshot
    /// is a cache, and what is not written now the next scan learns
    /// again. Returns whether the file says what this says.
    pub fn save(&mut self, path: &Path) -> std::io::Result<bool> {
        Ok(self.save_within(path, Duration::ZERO)?.is_ok())
    }

    /// Has the file at `path` say what this says, as
    /// [`save_under`](Self::save_under) does, under the lock on it: not
    /// where another process holds that lock past `upto`.
    pub fn save_within(
        &mut self,
        path: &Path,
        upto: Duration,
    ) -> std::io::Result<Result<(), Unsaved>> {
        match Snapshot::lock(path, upto)? {
            Ok(lock) if self.save_under(path, &lock)? => Ok(Ok(())),
            Ok(_) => Ok(Err(Unsaved::Written)),
            Err(held) => Ok(Err(held)),
        }
    }

    /// The lock on the snapshot at `path`, waited for no longer than
    /// `upto`: while it is held no other process writes a snapshot there.
    pub fn lock(path: &Path, upto: Duration) -> std::io::Result<Result<Locked, Unsaved>> {
        locked(path, upto)
    }

    /// Has the file at `path`, whose lock is held, say what this says:
    /// with one more record where the file is still as this left it and
    /// the record is small beside it, else written whole in one step.
    /// Nothing is synced. Returns whether it is written: not where
    /// another process wrote the file after this was read from it, which
    /// is then left as that process wrote it.
    pub fn save_under(&mut self, path: &Path, _lock: &Locked) -> std::io::Result<bool> {
        let file = opened(path)?;
        let as_read = match (&self.read_as, &file) {
            (Some(read), Some(file)) => read.holds(file)?,
            (Some(_), None) => false,
            (None, _) => true,
        };
        if !as_read {
            return Ok(false);
        }
        let len = file
            .as_ref()
            .map(File::metadata)
            .transpose()?
            .map(|m| m.len());
        match (&mut self.origin, &file) {
            (Some(origin), Some(file)) if Some(origin.len) == len => {
                if !self.noted.is_empty() {
                    let (record, sum) = super::journal::sealed(&self.noted, &origin.chain);
                    file.write_all_at(&record, origin.len)?;
                    origin.len += record.len() as u64;
                    origin.chain = sum;
                    self.read_as = Some(Mark::read(file, origin.whole, origin.len)?);
                }
            }
            _ => self.put_whole(path)?,
        }
        self.noted.clear();
        self.changed = false;
        Ok(true)
    }

    /// Writes the file at `path` whole, as another file under that name.
    fn put_whole(&mut self, path: &Path) -> std::io::Result<()> {
        let bytes = self.encode();
        let meta = crate::control::put(path, &bytes)?;
        let len = bytes.len() as u64;
        let ends = &bytes[bytes.len() - CHECKSUM..];
        self.read_as = Some(Mark::of(&meta, bytes.len(), ends, &[]));
        self.origin = Some(Origin {
            dev: meta.dev(),
            ino: meta.ino(),
            whole: len,
            len,
            chain: ends.try_into().unwrap(),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{index, stat};
    use super::*;
    use alt_git_codec::HashAlgo;

    const ALGO: HashAlgo = HashAlgo::Sha1;

    fn kept(path: &Path) {
        let files = index(&[("a", 1), ("b", 2), ("c", 3)]);
        let mut s = Snapshot::of_index(&files, &[1; 20], ALGO, None);
        // what hides a change of `a`
        s.set_stat(0, Some(stat(9)));
        assert!(s.save(path).unwrap());
    }

    fn stats(path: &Path) -> Vec<Option<u64>> {
        let read = Snapshot::load(path, ALGO).unwrap();
        read.entries.iter().map(|e| e.stat.map(|s| s.ino)).collect()
    }

    #[test]
    fn what_another_wrote_since_this_was_read_is_not_written_over() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let path = tmp.path().join("index.scan");
        kept(&path);
        let mut reads_all = Snapshot::load(&path, ALGO).unwrap();
        let mut learns = Snapshot::load(&path, ALGO).unwrap();
        let mut learns_much = Snapshot::load(&path, ALGO).unwrap();
        // one takes the record back and adds that to the file
        reads_all.set_stat(0, None);
        assert!(reads_all.save(&path).unwrap());
        assert_eq!(stats(&path), [None, None, None]);
        // the others still have it, and learned something meanwhile
        learns.set_stat(1, Some(stat(5)));
        assert!(!learns.save(&path).unwrap());
        learns_much.origin = None;
        learns_much.set_stat(2, Some(stat(6)));
        assert!(!learns_much.save(&path).unwrap());
        assert_eq!(stats(&path), [None, None, None]);
        // the one whose file it is goes on adding to it
        reads_all.set_stat(2, Some(stat(7)));
        assert!(reads_all.save(&path).unwrap());
        assert_eq!(stats(&path), [None, None, Some(7)]);
    }

    #[test]
    fn a_file_written_whole_meanwhile_is_not_written_over_either() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let path = tmp.path().join("index.scan");
        kept(&path);
        let mut learns = Snapshot::load(&path, ALGO).unwrap();
        // the file replaced, the one before kept so that its inode is
        let before = tmp.path().join("before");
        std::fs::hard_link(&path, &before).unwrap();
        let mut reads_all = Snapshot::load(&path, ALGO).unwrap();
        reads_all.origin = None;
        reads_all.set_stat(0, None);
        assert!(reads_all.save(&path).unwrap());
        learns.set_stat(1, Some(stat(5)));
        assert!(!learns.save(&path).unwrap());
        assert_eq!(stats(&path), [None, None, None]);
        // what follows a file is written over the file it follows
        let files = index(&[("a", 1), ("b", 2), ("c", 3), ("d", 4)]);
        let read = Snapshot::load(&path, ALGO).unwrap();
        let mut next = Snapshot::of_index(&files, &[2; 20], ALGO, Some(&read));
        assert!(next.save(&path).unwrap());
        assert_eq!(stats(&path), [None, None, None, None]);
    }

    #[test]
    fn a_file_of_the_same_inode_and_length_that_holds_something_else_is_another() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let path = tmp.path().join("index.scan");
        kept(&path);
        let mut whole = Snapshot::load(&path, ALGO).unwrap();
        let mut record = Snapshot::load(&path, ALGO).unwrap();
        // what a file written anew twice says when it comes by the inode
        // of the one read: as long, the record that hid the change gone
        let files = index(&[("a", 1), ("b", 2), ("c", 3)]);
        let mut right = Snapshot::of_index(&files, &[1; 20], ALGO, None);
        right.set_stat(1, Some(stat(8)));
        let inode = std::fs::metadata(&path).unwrap().ino();
        std::fs::write(&path, right.encode()).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().ino(), inode);
        whole.origin = None;
        whole.set_stat(2, Some(stat(6)));
        assert!(!whole.save(&path).unwrap());
        record.set_stat(2, Some(stat(6)));
        assert!(!record.save(&path).unwrap());
        assert_eq!(stats(&path), [None, Some(8), None]);
    }

    #[test]
    fn a_lock_another_holds_is_not_waited_for_longer_than_asked() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let path = tmp.path().join("index.scan");
        kept(&path);
        // whoever held the lock last left its id in the lock file
        let mut lock = std::fs::OpenOptions::new();
        let lock = lock.read(true).write(true).open(lock_path(&path)).unwrap();
        assert_eq!(holder(&lock), Some(std::process::id()));
        lock.write_all_at(b"4194000 ", 0).unwrap();
        alt_os::sys::flock(&lock, alt_os::sys::LOCK_EX).unwrap();
        let mut learns = Snapshot::load(&path, ALGO).unwrap();
        learns.set_stat(1, Some(stat(5)));
        let began = Instant::now();
        assert!(!learns.save(&path).unwrap());
        assert!(began.elapsed() < Duration::from_millis(500));
        let waited = learns
            .save_within(&path, Duration::from_millis(60))
            .unwrap();
        assert_eq!(waited, Err(Unsaved::Held(Some(4194000))));
        assert!(began.elapsed() >= Duration::from_millis(60));
        assert_eq!(stats(&path), [Some(9), None, None]);
        // given up while this waits, the lock is taken
        let gives_up = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(lock);
        });
        let waited = learns.save_within(&path, Duration::from_secs(30)).unwrap();
        assert_eq!(waited, Ok(()));
        gives_up.join().unwrap();
        assert_eq!(stats(&path), [Some(9), Some(5), None]);
    }

    #[test]
    fn one_that_forgot_what_it_took_over_is_written_over_what_another_wrote() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let path = tmp.path().join("index.scan");
        kept(&path);
        let mut reads_all = Snapshot::load(&path, ALGO).unwrap();
        let mut learns = Snapshot::load(&path, ALGO).unwrap();
        reads_all.forget_stats();
        assert!(reads_all.changed);
        reads_all.set_stat(1, Some(stat(4)));
        learns.set_stat(2, Some(stat(5)));
        assert!(learns.save(&path).unwrap());
        assert_eq!(stats(&path), [Some(9), None, Some(5)]);
        assert!(reads_all.save(&path).unwrap());
        assert_eq!(stats(&path), [None, Some(4), None]);
        // and the other, which took over what is gone, is not
        learns.set_stat(0, Some(stat(9)));
        assert!(!learns.save(&path).unwrap());
        assert_eq!(stats(&path), [None, Some(4), None]);
    }

    #[test]
    fn one_that_took_nothing_over_is_written_whatever_is_there() {
        let tmp = alt_os::temp::tempdir().unwrap();
        let path = tmp.path().join("index.scan");
        let files = index(&[("a", 1)]);
        let mut first = Snapshot::of_index(&files, &[1; 20], ALGO, None);
        assert!(first.save(&path).unwrap());
        std::fs::write(&path, b"not a snapshot").unwrap();
        let mut second = Snapshot::of_index(&files, &[1; 20], ALGO, None);
        second.set_stat(0, Some(stat(4)));
        assert!(second.save(&path).unwrap());
        assert_eq!(stats(&path), [Some(4)]);
    }
}
