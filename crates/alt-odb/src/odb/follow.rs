//! A database as a command that only reads holds it, and one held across
//! commands before such a command.

use std::path::PathBuf;

use super::{Access, Odb};
use crate::synced::Marker;
use crate::{NativeOdb, OdbError};

impl Odb {
    /// Whether an append file is no longer as this handle read it (see
    /// [`alt_store::BlobStore::changed_on_disk`]).
    fn changed_on_disk(&self) -> Result<bool, OdbError> {
        let tier1 = match self.tier1.get() {
            Some(tier1) => tier1.file_len()? != tier1.appended_len(),
            None => false,
        };
        Ok(tier1
            || self.map.file_len()? != self.map.appended_len()
            || self.blobs.changed_on_disk()?)
    }

    /// Whether a writer has the append lock now.
    fn locked(&self) -> Result<bool, OdbError> {
        use alt_os::sys::{LOCK_NB, LOCK_SH, flock};
        // a descriptor of its own, whose lock is given up again as it goes
        let lock = crate::lock::Held(std::fs::File::open(self.alt_dir.join("odb.lock"))?);
        match flock(&lock.0, LOCK_SH | LOCK_NB) {
            Ok(()) => Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(true),
            Err(e) => Err(e.into()),
        }
    }

    /// Read-path catch-up for a long-lived odb (the daemon between requests):
    /// brings the in-memory state up to date with on-disk writes by concurrent
    /// processes, then releases — reusing the proven write-path catch-up so a
    /// torn tail is handled correctly. Must not be called mid-batch (it is a
    /// request-boundary operation; a batch always reaches `flush` first).
    pub fn refresh(&mut self) -> Result<(), OdbError> {
        // a handle that is refreshed is one that lives across requests
        self.map.keep_reads();
        self.blobs.keep_reads();
        self.acquire()?;
        // the handle now holds what other writers appended and takes it
        // for stored: a sink syncs that as it does the handle's own
        let held = (self.defer && !alt_store::relaxed_durability()).then(|| {
            let generation = Marker::read(&self.durable_path).generation();
            self.appended_whole().map(|whole| (whole, generation))
        });
        self.release();
        if let Some(held) = held.transpose()? {
            self.deferred.lock().unwrap().whole = Some(held);
        }
        Ok(())
    }
}

impl NativeOdb {
    /// Names the database to be read and nothing else, for a check that
    /// must leave it as it finds it: opening creates, repairs and indexes
    /// nothing, and a write through this handle fails.
    pub fn read_only(alt_dir: impl Into<PathBuf>) -> Self {
        Self {
            access: Access::Check,
            ..Self::deferred(alt_dir)
        }
    }

    /// Names the database for a command that only reads. Opening creates
    /// and repairs nothing and leaves the logs, the marker and the lock
    /// file as they are; index runs, a cache, are built over synced
    /// records that have none, as by any open but a check's.
    pub fn reading(alt_dir: impl Into<PathBuf>) -> Self {
        Self {
            access: Access::Read,
            ..Self::deferred(alt_dir)
        }
    }

    /// [`Self::refresh`] unless a batch is open: the handle then holds
    /// the write lock, read what every other writer had appended when it
    /// took it, and nothing was appended by another since.
    pub fn refresh_unless_writing(&mut self) -> Result<(), OdbError> {
        match self.odb.get_mut() {
            Some(odb) if !odb.held => odb.refresh(),
            _ => Ok(()),
        }
    }

    /// Whether this handle was named to be read ([`Self::reading`],
    /// [`Self::read_only`]).
    pub fn is_read_only(&self) -> bool {
        self.access != Access::Write
    }

    /// Whether this handle was named for a check ([`Self::read_only`]),
    /// which leaves every file as it finds it.
    pub fn is_check(&self) -> bool {
        self.access == Access::Check
    }

    /// [`Self::refresh`] for a command that only reads: no lock is taken
    /// and nothing is written. A store whose files other writers appended
    /// to, or took records out of, since this handle read them is let go
    /// of, and so is one whose marker an older alt wrote; the next read
    /// opens it as it is then; what a dead writer left unfinished is
    /// passed over by that open and stays in the files. Must not be called
    /// mid-batch.
    pub fn follow(&mut self) -> Result<(), OdbError> {
        self.follow_past(false)
    }

    /// [`Self::follow`] for a reader that asks for nothing a ref did not
    /// name when this handle read the store. Where the files only grew
    /// since and a writer has the append lock, the handle is kept as it
    /// is: the next read would open the store under that lock, shared,
    /// and wait for the writer's whole batch to end, for objects no ref
    /// the reader knows names.
    pub fn follow_behind_writer(&mut self) -> Result<(), OdbError> {
        self.follow_past(true)
    }

    fn follow_past(&mut self, behind_writer: bool) -> Result<(), OdbError> {
        let Some(odb) = self.odb.get_mut() else {
            return Ok(());
        };
        // a handle that is followed is one that lives across requests
        odb.map.keep_reads();
        odb.blobs.keep_reads();
        // records taken out and others appended since can leave a file
        // as long as it was: the marker's generation tells of the first.
        // An older alt moves none when it takes records out, and leaves
        // a marker that records none: under such a marker the handle is
        // not kept from one request to the next
        let marker = Marker::read(&odb.durable_path);
        let now = marker.generation();
        let moved = odb.generation.replace(now).is_some_and(|at| at != now);
        let grown =
            || Ok::<_, OdbError>(odb.changed_on_disk()? && !(behind_writer && odb.locked()?));
        if moved || marker.recorded().is_none() || grown()? {
            self.odb.take();
        }
        Ok(())
    }
}
