//! The objects of a repository as one view of it holds them, read within what
//! an answer may read.
use super::{READ, STRUCTURED, WORK};
use alt_git_codec::{Commit, HashAlgo, ObjectId, ObjectKind, Tag, Tree};
use alt_server_store::{Error, PackView, Result, Store};
use std::io::Read;

pub(super) struct Reader<'a> {
    store: &'a Store,
    pub(super) view: &'a PackView,
    remaining: u64,
}
impl<'a> Reader<'a> {
    pub(super) fn new(store: &'a Store, view: &'a PackView) -> Self {
        Self::with(store, view, WORK)
    }
    /// one that reads `remaining` bytes at the most
    pub(super) fn with(store: &'a Store, view: &'a PackView, remaining: u64) -> Self {
        Reader {
            store,
            view,
            remaining,
        }
    }
    /// what kind of object `oid` is and its size, which takes nothing of what is read
    pub(super) fn sized(&self, oid: ObjectId) -> Result<(ObjectKind, u64)> {
        self.store.viewed_object(self.view, oid)
    }
    pub(super) fn object(&mut self, oid: ObjectId) -> Result<(ObjectKind, Vec<u8>)> {
        self.within(oid, STRUCTURED as u64)?
            .ok_or(Error::Limit(READ))
    }
    /// The object `oid` where it is `most` bytes or fewer, and none where it is
    /// larger: an object stored as a delta is restored whole to be opened, so
    /// its size is asked before.
    pub(super) fn within(
        &mut self,
        oid: ObjectId,
        most: u64,
    ) -> Result<Option<(ObjectKind, Vec<u8>)>> {
        if self.sized(oid)?.1 > most {
            return Ok(None);
        }
        let (kind, size, file) = self.store.open_viewed_object(self.view, oid)?;
        if size > self.remaining {
            return Err(Error::Limit(READ));
        }
        self.remaining -= size;
        let mut raw = Vec::new();
        file.take(size + 1).read_to_end(&mut raw)?;
        if raw.len() as u64 != size || ObjectId::hash_object(HashAlgo::Sha1, kind, &raw) != oid {
            return Err(Error::Integrity("preview object identity"));
        }
        Ok(Some((kind, raw)))
    }
    /// the first `most` bytes of the object `oid`, or all of it where it is shorter
    pub(super) fn beginning(&mut self, oid: ObjectId, most: u64) -> Result<Vec<u8>> {
        let (_, size, file) = self.store.open_viewed_object(self.view, oid)?;
        let read = size.min(most);
        if read > self.remaining {
            return Err(Error::Limit(READ));
        }
        self.remaining -= read;
        let mut raw = Vec::new();
        file.take(read).read_to_end(&mut raw)?;
        Ok(raw)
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
