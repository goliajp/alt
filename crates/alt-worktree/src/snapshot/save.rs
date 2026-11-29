//! Writing a snapshot's file. What a snapshot says and did not learn
//! itself it took over from the file it was read from, and the file may
//! have been corrected since: a snapshot is written only over the file
//! it took that from, as that file was. One read from a file another
//! process wrote in the meantime is not written, and what it learned is
//! learned again by the next scan.

use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;

use super::Snapshot;
use super::file::{CHECKSUM, Origin};

/// The file at `path`, made where there is none, with a lock on it that
/// lasts while the returned file is open: no other process writes a
/// snapshot there meanwhile. A process that waited for the lock while
/// the file was replaced takes the lock of the file that replaced it.
fn locked(path: &Path) -> std::io::Result<std::fs::File> {
    loop {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        alt_os::sys::flock(&file, alt_os::sys::LOCK_EX)?;
        let held = file.metadata()?;
        match std::fs::metadata(path) {
            Ok(named) if (named.dev(), named.ino()) == (held.dev(), held.ino()) => return Ok(file),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
}

impl Snapshot {
    /// Has the file at `path` say what this says: with one more record
    /// where the file is still as this left it and the record is small
    /// beside it, else written whole in one step. Nothing is synced.
    /// Returns whether the file says it now: not where another process
    /// wrote the file after this was read from it, which is then left
    /// as that process wrote it.
    pub fn save(&mut self, path: &Path) -> std::io::Result<bool> {
        let file = locked(path)?;
        let meta = file.metadata()?;
        let found = (meta.dev(), meta.ino(), meta.len());
        if self.read_as.is_some_and(|read| read != found) {
            return Ok(false);
        }
        match &mut self.origin {
            Some(origin) if origin.len == meta.len() => {
                if !self.noted.is_empty() {
                    let (record, sum) = super::journal::sealed(&self.noted, &origin.chain);
                    file.write_all_at(&record, origin.len)?;
                    origin.len += record.len() as u64;
                    origin.chain = sum;
                    self.read_as = Some((found.0, found.1, origin.len));
                }
            }
            _ => {
                let bytes = self.encode();
                let meta = crate::control::put(path, &bytes)?;
                let len = bytes.len() as u64;
                self.read_as = Some((meta.dev(), meta.ino(), len));
                self.origin = Some(Origin {
                    dev: meta.dev(),
                    ino: meta.ino(),
                    whole: len,
                    len,
                    chain: bytes[bytes.len() - CHECKSUM..].try_into().unwrap(),
                });
            }
        }
        self.noted.clear();
        self.changed = false;
        Ok(true)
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
