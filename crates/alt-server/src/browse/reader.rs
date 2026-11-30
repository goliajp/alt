//! The objects of a repository as one view of it holds them, read within what
//! an answer may read and do.
use super::{READ, STRUCTURED, WORK};
use alt_git_codec::{Commit, HashAlgo, ObjectId, ObjectKind, Tag, Tree};
use alt_pack_segment::{CommitInfo, Oid};
use alt_server_store::{Error, PackView, Result, Store};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// what an answer is ended with that did all the work one answer does
pub(super) const STEPS: &str = "browse work steps";
/// An object stored as a delta is restored whole to be opened: one larger
/// than this is not opened for its beginning alone.
const RESTORED: u64 = 8 * 1024 * 1024;

/// Where the objects of an answer are: the segments of a view, or in the
/// tests of this crate a handful made in memory.
pub(super) trait Objects {
    /// the kind of an object, its size and whether it is stored as a delta,
    /// with nothing of it read
    fn sized(&self, oid: ObjectId) -> Result<(ObjectKind, u64, bool)>;
    fn open(&self, oid: ObjectId) -> Result<(ObjectKind, u64, Box<dyn Read + Send + Sync>)>;
    /// the tree and the parents of a commit, as the commit graph has them
    fn known(&self, oid: &Oid) -> Option<CommitInfo>;
}

/// the objects of a view of a store
pub(super) struct Stored<'a>(pub(super) &'a Store, pub(super) &'a PackView);
impl Objects for Stored<'_> {
    fn sized(&self, oid: ObjectId) -> Result<(ObjectKind, u64, bool)> {
        self.0.viewed_object(self.1, oid)
    }
    fn open(&self, oid: ObjectId) -> Result<(ObjectKind, u64, Box<dyn Read + Send + Sync>)> {
        let (kind, size, stream) = self.0.open_viewed_object(self.1, oid)?;
        Ok((kind, size, Box::new(stream)))
    }
    fn known(&self, oid: &Oid) -> Option<CommitInfo> {
        self.1.segments.commit(oid)
    }
}

pub(super) struct Reader<'a> {
    objects: &'a dyn Objects,
    /// set once nobody waits for the answer
    gone: Option<&'a AtomicBool>,
    /// the bytes of objects that may be read still
    remaining: u64,
    /// the steps of work that may be done still
    steps: u64,
}
impl<'a> Reader<'a> {
    pub(super) fn new(objects: &'a dyn Objects, gone: Option<&'a AtomicBool>) -> Self {
        Reader {
            objects,
            gone,
            remaining: WORK,
            steps: u64::MAX,
        }
    }
    /// one that reads `bytes` of objects at the most
    pub(super) fn within_bytes(mut self, bytes: u64) -> Self {
        self.remaining = bytes;
        self
    }
    /// one that does `steps` of work at the most
    pub(super) fn within_steps(mut self, steps: u64) -> Self {
        self.steps = steps;
        self
    }
    /// has it do `steps` of work and read all an answer may from here on,
    /// whatever it did and read so far
    pub(super) fn allow(&mut self, steps: u64) {
        self.steps = steps;
        self.remaining = WORK;
    }
    /// Counts `steps` of work done: an answer nobody waits for is ended, and
    /// one that did all the work an answer does.
    pub(super) fn spend(&mut self, steps: u64) -> Result<()> {
        if self.gone.is_some_and(|gone| gone.load(Relaxed)) {
            return Err(Error::Busy("the request is waited for no longer"));
        }
        self.steps = (self.steps.checked_sub(steps)).ok_or(Error::Limit(STEPS))?;
        Ok(())
    }
    pub(super) fn known(&self, oid: &Oid) -> Result<CommitInfo> {
        let known = self.objects.known(oid);
        known.ok_or(Error::Integrity("commit of a history"))
    }
    /// what kind of object `oid` is and its size, which takes nothing of what is read
    pub(super) fn sized(&self, oid: ObjectId) -> Result<(ObjectKind, u64)> {
        let (kind, size, _) = self.objects.sized(oid)?;
        Ok((kind, size))
    }
    /// takes `bytes` of what may be read, before anything is opened for them
    fn take(&mut self, bytes: u64) -> Result<()> {
        self.spend(1)?;
        self.remaining = (self.remaining.checked_sub(bytes)).ok_or(Error::Limit(READ))?;
        Ok(())
    }
    pub(super) fn object(&mut self, oid: ObjectId) -> Result<(ObjectKind, Vec<u8>)> {
        self.within(oid, STRUCTURED as u64)?
            .ok_or(Error::Limit(READ))
    }
    /// The object `oid` where it is `most` bytes or fewer, and none where it is
    /// larger. Its size is told by the index, and held against what is left
    /// to read before the object is opened.
    pub(super) fn within(
        &mut self,
        oid: ObjectId,
        most: u64,
    ) -> Result<Option<(ObjectKind, Vec<u8>)>> {
        let (_, size, _) = self.objects.sized(oid)?;
        if size > most {
            return Ok(None);
        }
        self.take(size)?;
        let (kind, size, file) = self.objects.open(oid)?;
        let mut raw = Vec::new();
        file.take(size + 1).read_to_end(&mut raw)?;
        if raw.len() as u64 != size || ObjectId::hash_object(HashAlgo::Sha1, kind, &raw) != oid {
            return Err(Error::Integrity("preview object identity"));
        }
        Ok(Some((kind, raw)))
    }
    /// The object `oid` to be read from its start, all of it counted as read.
    /// It is not held to its id: whoever is sent it reads it as it comes. One
    /// stored as a delta was restored whole to be opened, in memory that
    /// pushes are verified in: its bytes are taken out here and that memory
    /// is given back, so that none of it is held for as long as a reader
    /// takes to be sent the object.
    pub(super) fn opened(&mut self, oid: ObjectId) -> Result<Box<dyn Read + Send + Sync>> {
        let (_, size, delta) = self.objects.sized(oid)?;
        self.take(size)?;
        let file = self.objects.open(oid)?.2;
        if !delta {
            return Ok(file);
        }
        let mut whole = Vec::new();
        file.take(size + 1).read_to_end(&mut whole)?;
        Ok(Box::new(std::io::Cursor::new(whole)))
    }
    /// The first `most` bytes of the object `oid`, or all of it where it is
    /// shorter; none of one that would be restored whole for them and is too
    /// large for that. What is counted as read is what opening it takes: all
    /// of an object stored as a delta.
    pub(super) fn beginning(&mut self, oid: ObjectId, most: u64) -> Result<Option<Vec<u8>>> {
        let (_, size, delta) = self.objects.sized(oid)?;
        if delta && size > RESTORED {
            return Ok(None);
        }
        self.take(if delta { size } else { size.min(most) })?;
        let (_, _, file) = self.objects.open(oid)?;
        let mut raw = Vec::new();
        file.take(most).read_to_end(&mut raw)?;
        Ok(Some(raw))
    }
    /// What is at `path` in the tree of `commit`, with the commit a tag was
    /// followed to and whether it is a directory; the tree itself where the
    /// path is empty.
    pub(super) fn at(
        &mut self,
        commit: ObjectId,
        path: &[u8],
    ) -> Result<(ObjectId, ObjectId, bool)> {
        let (commit_id, commit) = self.commit(commit)?;
        let mut oid = commit.tree().ok_or(Error::Integrity("commit tree"))?;
        let mut directory = true;
        if !path.is_empty() {
            for component in path.split(|b| *b == b'/') {
                if !directory {
                    return Err(Error::Precondition("tree path is not a directory"));
                }
                let tree = self.tree(oid)?;
                let entry = tree
                    .entries
                    .into_iter()
                    .find(|e| e.name.as_slice() == component)
                    .ok_or(Error::Precondition("tree path absent"))?;
                // a link names a commit of another repository: whatever of this
                // one has that id is not at this path
                if entry.mode.is_gitlink() {
                    return Err(Error::Precondition("tree path is a link"));
                }
                directory = entry.mode.is_tree();
                oid = entry.oid;
            }
        }
        Ok((commit_id, oid, directory))
    }
    pub(super) fn commit(&mut self, mut oid: ObjectId) -> Result<(ObjectId, Commit)> {
        for _ in 0..8 {
            let (kind, raw) = self.object(oid)?;
            match kind {
                ObjectKind::Commit => {
                    return Ok((
                        oid,
                        Commit::parse(&raw).map_err(|_| Error::Integrity("commit preview"))?,
                    ));
                }
                ObjectKind::Tag => {
                    oid = Tag::parse(&raw)
                        .map_err(|_| Error::Integrity("tag preview"))?
                        .object()
                        .ok_or(Error::Integrity("tag target"))?
                }
                _ => return Err(Error::Precondition("selected object is not a commit")),
            }
        }
        Err(Error::Limit("tag preview depth"))
    }
    pub(super) fn tree(&mut self, oid: ObjectId) -> Result<Tree> {
        let (kind, raw) = self.object(oid)?;
        if kind != ObjectKind::Tree {
            return Err(Error::Precondition("selected object is not a tree"));
        }
        Tree::parse(&raw, HashAlgo::Sha1).map_err(|_| Error::Integrity("tree preview"))
    }
}
