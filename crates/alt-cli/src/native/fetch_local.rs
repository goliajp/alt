//! A fetch from a repository on this machine: the objects copied from
//! it, as the other side of a fetch over the wire would send them.

use alt_git_codec::{Commit, Tag, Tree};
use alt_hash::KeyedIdSet;
use alt_repo::Repository;

use super::*;

impl NativeRepo<'_> {
    /// Copies `wants` and all they reach from the repository `from`, but
    /// for what `haves` reach here, as the other side of a fetch over the
    /// wire leaves out: an object that is here proves nothing of what it
    /// reaches, as a copy that failed halfway leaves some of it behind.
    pub(super) fn copied_from(
        &mut self,
        from: &Repository,
        wants: &[ObjectId],
        haves: &[ObjectId],
    ) -> Res<u64> {
        let algo = from.algo()?;
        if algo != self.store.algo()? {
            return Err(format!("the repository fetched from has {algo:?} object names").into());
        }
        let held = self.commits_reached(haves)?;
        let mut seen: KeyedIdSet<ObjectId> = KeyedIdSet::default();
        let mut ahead = wants.to_vec();
        let mut edges = Vec::new();
        let mut contents = Vec::new();
        let mut copied = 0;
        // commits and tags first, so that the trees of the held commits
        // they come to are known before any tree is copied
        while let Some(oid) = ahead.pop() {
            if !seen.insert(oid) {
                continue;
            }
            if held.contains(&oid) {
                edges.push(oid);
                continue;
            }
            let object = read_from(from, &oid)?;
            match object.kind {
                ObjectKind::Commit => {
                    let commit = Commit::parse(&object.data)?;
                    contents.extend(commit.tree());
                    ahead.extend(commit.parents());
                }
                ObjectKind::Tag => ahead.extend(Tag::parse(&object.data)?.object()),
                ObjectKind::Tree | ObjectKind::Blob => {
                    contents.push(oid);
                    continue;
                }
            }
            copied += object.data.len() as u64;
            self.store.odb.put(oid, object.kind, &object.data)?;
        }
        let mut known = self.contents_reached(&edges)?;
        while let Some(oid) = contents.pop() {
            if !known.insert(oid) {
                continue;
            }
            let object = read_from(from, &oid)?;
            if object.kind == ObjectKind::Tree {
                contents.extend(held_entries(&object.data, algo)?);
            }
            copied += object.data.len() as u64;
            self.store.odb.put(oid, object.kind, &object.data)?;
        }
        self.store.odb.flush()?;
        Ok(copied)
    }

    /// The commits `tips` reach here.
    fn commits_reached(&self, tips: &[ObjectId]) -> Res<KeyedIdSet<ObjectId>> {
        let mut reached: KeyedIdSet<ObjectId> = KeyedIdSet::default();
        let mut ahead = tips.to_vec();
        while let Some(oid) = ahead.pop() {
            if !reached.insert(oid) {
                continue;
            }
            let object = self
                .store
                .odb
                .get(&oid)?
                .ok_or_else(|| format!("object {oid} missing"))?;
            match object.kind {
                ObjectKind::Commit => ahead.extend(Commit::parse(&object.data)?.parents()),
                ObjectKind::Tag => ahead.extend(Tag::parse(&object.data)?.object()),
                ObjectKind::Tree | ObjectKind::Blob => {}
            }
        }
        Ok(reached)
    }

    /// The trees and files the trees of `commits` reach here.
    fn contents_reached(&self, commits: &[ObjectId]) -> Res<KeyedIdSet<ObjectId>> {
        let algo = self.store.algo()?;
        let mut reached: KeyedIdSet<ObjectId> = KeyedIdSet::default();
        let mut ahead = Vec::new();
        for oid in commits {
            let object = self
                .store
                .odb
                .get(oid)?
                .ok_or_else(|| format!("object {oid} missing"))?;
            if object.kind == ObjectKind::Commit {
                ahead.extend(Commit::parse(&object.data)?.tree());
            }
        }
        while let Some(oid) = ahead.pop() {
            if !reached.insert(oid) {
                continue;
            }
            let Some(entry) = self.store.odb.lookup(&oid)? else {
                return Err(format!("object {oid} missing").into());
            };
            if entry.kind == ObjectKind::Tree {
                let object = self
                    .store
                    .odb
                    .get(&oid)?
                    .ok_or_else(|| format!("object {oid} missing"))?;
                ahead.extend(held_entries(&object.data, algo)?);
            }
        }
        Ok(reached)
    }
}

fn read_from(from: &Repository, oid: &ObjectId) -> Res<alt_git_codec::RawObject> {
    Ok(from
        .read_object(oid)?
        .ok_or_else(|| format!("object {oid} missing from the repository fetched from"))?)
}

/// The objects the entries of a tree name, but for a submodule's commit,
/// which is not in the repository the tree is in.
fn held_entries(tree: &[u8], algo: HashAlgo) -> Res<impl Iterator<Item = ObjectId>> {
    let entries = Tree::parse(tree, algo)?.entries.into_iter();
    Ok(entries
        .filter(|e| e.mode.object_kind() != ObjectKind::Commit)
        .map(|e| e.oid))
}
