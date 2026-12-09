//! The descriptors a process holds on log files. They take no more than
//! a quarter of what the process may open: past that, opening a log
//! closes the file of the handle that went unused longest, which opens
//! it again by its path when it is next used. An operation holds the
//! file it works on until it is over, so that no lock it takes on the
//! file is dropped with a descriptor another thread closed.
//!
//! The path is the one the log was opened at, which the handle holds in
//! full. A log whose directory was moved or removed while its file was
//! closed is not found again: its handle fails, as the next process to
//! open it at its old path would.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use alt_os::sys;

struct Entry {
    /// the table's own reference, `None` while the file is closed; one
    /// that is the only reference is used by no operation
    file: Option<Arc<File>>,
    path: PathBuf,
    write: bool,
    /// the device and inode of the file first opened, which the file
    /// opened again by its path has to be
    id: (u64, u64),
    /// the tick of the last time the file was taken or given back
    used: u64,
}

#[derive(Default)]
struct Table {
    entries: HashMap<u64, Entry>,
    next: u64,
    tick: u64,
    /// the entries whose file is open, and those being opened
    open: usize,
}

static TABLE: Mutex<Option<Table>> = Mutex::new(None);

fn table() -> MutexGuard<'static, Option<Table>> {
    // nothing done under the lock leaves the table half changed
    TABLE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How many log files a process may hold open: a quarter of the
/// descriptors it may have, the rest left for everything else.
fn most() -> io::Result<usize> {
    let mut limit = sys::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid rlimit for the call to fill
    if unsafe { sys::getrlimit(sys::RLIMIT_NOFILE, &mut limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(usize::try_from(limit.rlim_cur / 4)
        .unwrap_or(usize::MAX)
        .max(4))
}

impl Table {
    fn tick(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }

    /// Counts one more file open, closing first the least recently used
    /// files no operation holds while `most` are open. Where every open
    /// file is held, the count goes past `most` rather than the open
    /// failing. The files closed are the caller's to drop once the table
    /// is free.
    fn room(&mut self, most: usize, closed: &mut Vec<Arc<File>>) {
        while self.open >= most {
            let idle = self.entries.values_mut().filter(|entry| {
                let file = entry.file.as_ref();
                file.is_some_and(|file| Arc::strong_count(file) == 1)
            });
            let Some(entry) = idle.min_by_key(|entry| entry.used) else {
                break;
            };
            closed.extend(entry.file.take());
            self.open -= 1;
        }
        self.open += 1;
    }
}

/// An entry of the table, there for as long as a lease on it lives.
struct Kept(u64);

impl Kept {
    /// The file, opened again by its path where it was closed.
    fn take(&self) -> io::Result<Arc<File>> {
        let most = most()?;
        let mut closed = Vec::new();
        let (path, write, id) = {
            let mut guard = table();
            let table = guard.get_or_insert_default();
            let tick = table.tick();
            let entry = table
                .entries
                .get_mut(&self.0)
                .expect("a kept file is in the table");
            entry.used = tick;
            if let Some(file) = &entry.file {
                return Ok(file.clone());
            }
            let of = (entry.path.clone(), entry.write, entry.id);
            table.room(most, &mut closed);
            of
        };
        drop(closed);
        let opened = OpenOptions::new().read(true).write(write).open(&path);
        let opened = opened.and_then(|file| same(file, id, &path));
        let mut guard = table();
        let table = guard.get_or_insert_default();
        let entry = table
            .entries
            .get_mut(&self.0)
            .expect("a kept file is in the table");
        match (opened, &entry.file) {
            (Err(e), _) => {
                table.open -= 1;
                Err(e)
            }
            // another lease on the entry opened it meanwhile
            (Ok(_), Some(theirs)) => {
                let theirs = theirs.clone();
                table.open -= 1;
                Ok(theirs)
            }
            (Ok(file), None) => {
                let file = Arc::new(file);
                entry.file = Some(file.clone());
                Ok(file)
            }
        }
    }

    fn given_back(&self) {
        let mut guard = table();
        let table = guard.get_or_insert_default();
        let tick = table.tick();
        if let Some(entry) = table.entries.get_mut(&self.0) {
            entry.used = tick;
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let entry = {
            let mut guard = table();
            let table = guard.get_or_insert_default();
            let entry = table.entries.remove(&self.0);
            if entry.as_ref().is_some_and(|entry| entry.file.is_some()) {
                table.open -= 1;
            }
            entry
        };
        drop(entry);
    }
}

/// `file`, opened again at `path`, where it is the file whose device
/// and inode are `id`; an error where something else stands there now.
fn same(file: File, id: (u64, u64), path: &Path) -> io::Result<File> {
    let meta = file.metadata()?;
    match (meta.dev(), meta.ino()) == id {
        true => Ok(file),
        false => Err(io::Error::other(format!(
            "{} is no longer the file the log was opened on",
            path.display()
        ))),
    }
}

/// What a lease holds: the entry, and the file while an operation is
/// on, with how many operations are.
struct Held {
    kept: Arc<Kept>,
    on: Mutex<(u32, Option<Arc<File>>)>,
}

impl Held {
    fn on(&self) -> MutexGuard<'_, (u32, Option<Arc<File>>)> {
        self.on.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A handle's hold on its log file.
pub(crate) struct Lease(Arc<Held>);

impl Lease {
    /// Counts `file`, just opened at `path` for writing too where
    /// `write`, against the files the process may hold, closing others
    /// that no operation uses to make room. The file stays open until
    /// the next operation on the lease is over.
    pub(crate) fn admit(path: &Path, write: bool, file: File) -> io::Result<Lease> {
        let meta = file.metadata()?;
        let most = most()?;
        let file = Arc::new(file);
        let mut closed = Vec::new();
        let id = {
            let mut guard = table();
            let table = guard.get_or_insert_default();
            table.room(most, &mut closed);
            let (id, used) = (table.next, table.tick());
            table.next += 1;
            let entry = Entry {
                file: Some(file.clone()),
                path: path.to_owned(),
                write,
                id: (meta.dev(), meta.ino()),
                used,
            };
            table.entries.insert(id, entry);
            id
        };
        drop(closed);
        Ok(Lease(Arc::new(Held {
            kept: Arc::new(Kept(id)),
            on: Mutex::new((0, Some(file))),
        })))
    }

    /// Another lease on the same open file, as a duplicated descriptor
    /// would be: for a sink.
    pub(crate) fn shared(&self) -> Lease {
        Lease(Arc::new(Held {
            kept: self.0.kept.clone(),
            on: Mutex::new((0, None)),
        }))
    }

    /// The file, held until the operation on the lease is over.
    pub(crate) fn file(&self) -> io::Result<Arc<File>> {
        let mut on = self.0.on();
        if let Some(file) = &on.1 {
            return Ok(file.clone());
        }
        let file = self.0.kept.take()?;
        on.1 = Some(file.clone());
        Ok(file)
    }

    /// An operation on the lease, over when what is returned is dropped.
    pub(crate) fn busy(&self) -> Busy {
        self.0.on().0 += 1;
        Busy(self.0.clone())
    }
}

/// An operation on a lease.
pub(crate) struct Busy(Arc<Held>);

impl Drop for Busy {
    fn drop(&mut self) {
        let mut on = self.0.on();
        on.0 -= 1;
        if on.0 == 0 {
            let file = on.1.take();
            drop(on);
            // the table may close it now; the descriptor stays open while
            // the table holds it too
            self.0.kept.given_back();
            drop(file);
        }
    }
}
