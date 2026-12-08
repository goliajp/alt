//! The commits a walk has read.

use alt_git_codec::{Commit, ObjectId, ObjectKind};
use alt_hash::IdMap;
use alt_repo::Repository;

use super::Res;

/// A commit as a walk needs it: when it was made, its parents and tree,
/// and the bytes of its object where it may yet be shown.
#[derive(Clone)]
pub(super) struct Node {
    pub(super) date: i64,
    pub(super) parents: Vec<ObjectId>,
    pub(super) tree: Option<ObjectId>,
    pub(super) data: Option<Vec<u8>>,
}

/// The commits a walk has read, each once.
pub(crate) struct Graph<'r> {
    pub(super) repo: &'r Repository,
    pub(super) nodes: IdMap<ObjectId, Node>,
    /// the object of a commit is kept with it until it is shown or left out
    bodies: bool,
}

impl<'r> Graph<'r> {
    pub(crate) fn new(repo: &'r Repository) -> Self {
        Graph {
            repo,
            nodes: IdMap::default(),
            bodies: true,
        }
    }

    /// For a walk that shows no commit.
    pub(super) fn without_bodies(repo: &'r Repository) -> Self {
        Graph {
            bodies: false,
            ..Graph::new(repo)
        }
    }

    fn read(&self, oid: ObjectId) -> Res<Node> {
        let (commit, object) = self.repo.peel(oid)?;
        if object.kind != ObjectKind::Commit {
            return Err(format!("{commit} is not a commit").into());
        }
        let parsed = Commit::parse(&object.data)?;
        Ok(Node {
            date: parsed.committer_date().unwrap_or(0),
            parents: parsed.parents().collect(),
            tree: parsed.tree(),
            data: Some(object.data),
        })
    }

    pub(super) fn node(&mut self, oid: ObjectId) -> Res<&Node> {
        if !self.nodes.contains_key(&oid) {
            let mut node = self.read(oid)?;
            if !self.bodies {
                node.data = None;
            }
            self.nodes.insert(oid, node);
        }
        Ok(&self.nodes[&oid])
    }

    /// Lets go of the object of `oid`, a commit no walk shows.
    pub(super) fn left_out(&mut self, oid: &ObjectId) {
        if let Some(node) = self.nodes.get_mut(oid) {
            node.data = None;
        }
    }

    /// The commit `oid` with the bytes of its object, which are taken
    /// from what is kept of it and read where nothing is.
    pub(super) fn taken(&mut self, oid: ObjectId) -> Res<(Node, Vec<u8>)> {
        self.node(oid)?;
        let kept = self.nodes.get_mut(&oid).expect("just read");
        let data = kept.data.take();
        let node = kept.clone();
        Ok(match data {
            Some(data) => (node, data),
            None if !self.bodies => (node, Vec::new()),
            None => {
                let read = self.read(oid)?;
                (node, read.data.unwrap_or_default())
            }
        })
    }
}
