//! A handful of objects made in memory, for the tests that hold an answer to
//! what it may read and do: every object opened is counted.
use super::reader::Objects;
use crate::git_packs::raw;
use alt_git_codec::{HashAlgo, ObjectId, ObjectKind};
use alt_pack_segment::{CommitInfo, Oid};
use alt_server_store::{Error, Result};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Default)]
pub(super) struct Made {
    objects: RefCell<HashMap<ObjectId, (ObjectKind, Vec<u8>)>>,
    commits: RefCell<HashMap<Oid, CommitInfo>>,
    deltas: RefCell<HashSet<ObjectId>>,
    /// how many objects were opened, and what they come to
    pub(super) opened: Cell<(u64, u64)>,
    /// how many bytes were read of the objects opened
    pub(super) read: Arc<AtomicU64>,
    /// how many of the objects opened are open still
    pub(super) open: Arc<AtomicU64>,
}
/// an object that counts what is read of it, and is counted while it is open
struct Counted(std::io::Cursor<Vec<u8>>, Arc<AtomicU64>, Arc<AtomicU64>);
impl Read for Counted {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let read = self.0.read(into)?;
        self.1.fetch_add(read as u64, Relaxed);
        Ok(read)
    }
}
impl Drop for Counted {
    fn drop(&mut self) {
        self.2.fetch_sub(1, Relaxed);
    }
}
impl Made {
    fn object(&self, kind: ObjectKind, raw: Vec<u8>) -> ObjectId {
        let oid = ObjectId::hash_object(HashAlgo::Sha1, kind, &raw);
        self.objects.borrow_mut().insert(oid, (kind, raw));
        oid
    }
    pub(super) fn blob(&self, raw: &[u8]) -> ObjectId {
        self.object(ObjectKind::Blob, raw.to_vec())
    }
    /// a tree of entries given in its order: each a mode, a name and an id
    pub(super) fn tree(&self, entries: &[(&str, &[u8], ObjectId)]) -> ObjectId {
        let mut raw = Vec::new();
        for (mode, name, oid) in entries {
            raw.extend_from_slice(mode.as_bytes());
            raw.push(b' ');
            raw.extend_from_slice(name);
            raw.push(0);
            raw.extend_from_slice(oid.as_bytes());
        }
        self.object(ObjectKind::Tree, raw)
    }
    pub(super) fn commit(&self, tree: ObjectId, parents: &[ObjectId], message: &[u8]) -> ObjectId {
        let mut text = format!("tree {tree}\n");
        for parent in parents {
            text += &format!("parent {parent}\n");
        }
        text += "author A <a@example.test> 1 +0000\ncommitter A <a@example.test> 1 +0000\n\n";
        let oid = self.object(ObjectKind::Commit, [text.as_bytes(), message].concat());
        let mut commits = self.commits.borrow_mut();
        let above = |parent: &ObjectId| commits[&raw(*parent)].generation;
        let info = CommitInfo {
            tree: raw(tree),
            generation: parents.iter().map(above).max().unwrap_or(0) + 1,
            parents: parents.iter().map(|parent| raw(*parent)).collect(),
        };
        commits.insert(raw(oid), info);
        oid
    }
    /// has the object count as one stored as a delta
    pub(super) fn delta(&self, oid: ObjectId) {
        self.deltas.borrow_mut().insert(oid);
    }
}
impl Objects for Made {
    fn sized(&self, oid: ObjectId) -> Result<(ObjectKind, u64, bool)> {
        let objects = self.objects.borrow();
        let (kind, raw) = objects.get(&oid).ok_or(Error::Unauthorized)?;
        Ok((*kind, raw.len() as u64, self.deltas.borrow().contains(&oid)))
    }
    fn open(&self, oid: ObjectId) -> Result<(ObjectKind, u64, Box<dyn Read + Send + Sync>)> {
        let objects = self.objects.borrow();
        let (kind, raw) = objects.get(&oid).ok_or(Error::Unauthorized)?;
        let (count, bytes) = self.opened.get();
        self.opened.set((count + 1, bytes + raw.len() as u64));
        Ok((
            *kind,
            raw.len() as u64,
            Box::new(Counted(
                std::io::Cursor::new(raw.clone()),
                self.read.clone(),
                {
                    self.open.fetch_add(1, Relaxed);
                    self.open.clone()
                },
            )),
        ))
    }
    fn known(&self, oid: &Oid) -> Option<CommitInfo> {
        self.commits.borrow().get(oid).cloned()
    }
}
