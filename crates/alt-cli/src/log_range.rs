//! Which commits a log shows: those a range leaves, and of them those
//! that change the paths asked about.
//!
//! A range is worked out as git works it out. The commits are taken
//! newest first, those of the side that is left out among them; one of
//! that side marks its parents as left out, down through every commit
//! read so far. The walk ends when nothing of the other side waits and
//! what waits is older than the last commit kept, with five more commits
//! taken for good measure: the dates commits carry are not always in the
//! order of the history.
//!
//! Paths cut the history down as git's default does: a commit that has
//! the paths as one of its parents has them is not shown, and only that
//! parent is followed.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use alt_git_codec::{Commit, ObjectId, ObjectKind, Tree};
use alt_hash::{IdMap, IdSet};
use alt_repo::Repository;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

mod limited;
pub(crate) use limited::limited;

/// A commit as a walk needs it: when it was made, its parents and tree.
#[derive(Clone)]
struct Node {
    date: i64,
    parents: Vec<ObjectId>,
    tree: Option<ObjectId>,
    data: Vec<u8>,
}

/// The commits a walk has read, each once.
pub(crate) struct Graph<'r> {
    repo: &'r Repository,
    nodes: IdMap<ObjectId, Node>,
}

impl<'r> Graph<'r> {
    pub(crate) fn new(repo: &'r Repository) -> Self {
        Graph {
            repo,
            nodes: IdMap::default(),
        }
    }

    fn node(&mut self, oid: ObjectId) -> Res<&Node> {
        if !self.nodes.contains_key(&oid) {
            let (commit, object) = self.repo.peel(oid)?;
            if object.kind != ObjectKind::Commit {
                return Err(format!("{commit} is not a commit").into());
            }
            let parsed = Commit::parse(&object.data)?;
            let node = Node {
                date: parsed.committer_date().unwrap_or(0),
                parents: parsed.parents().collect(),
                tree: parsed.tree(),
                data: object.data,
            };
            self.nodes.insert(oid, node);
        }
        Ok(&self.nodes[&oid])
    }

    /// The commit `oid` with the bytes of its object, which are taken
    /// from what is kept of it.
    fn taken(&mut self, oid: ObjectId) -> Res<Node> {
        self.node(oid)?;
        let kept = self.nodes.get_mut(&oid).expect("just read");
        Ok(Node {
            date: kept.date,
            parents: kept.parents.clone(),
            tree: kept.tree,
            data: std::mem::take(&mut kept.data),
        })
    }
}

/// Which of the commits selected a log shows.
pub(crate) struct Wanted<'a> {
    pub(crate) paths: &'a [String],
    pub(crate) limit: usize,
    /// only the first parent of each commit is followed
    pub(crate) first_parent: bool,
    /// whether a commit is shown, from its object and how many parents
    /// it has
    pub(crate) keep: &'a dyn Fn(&[u8], usize) -> bool,
}

/// What a log is asked to show.
pub(crate) struct Selection<'r> {
    /// the commits it starts from
    starts: Vec<ObjectId>,
    /// the commits a range leaves; every commit where there is no range
    within: Option<IdSet<ObjectId>>,
    /// the commits read to work the range out, which are not read again
    graph: Graph<'r>,
}

/// The two sides of `A..B` or `A...B` and whether it has three dots; an
/// empty side is `HEAD`.
pub(crate) fn sides(spec: &str) -> Option<(&str, &str, bool)> {
    let (left, right, both) = match spec.split_once("...") {
        Some((left, right)) => (left, right, true),
        None => spec.split_once("..").map(|(l, r)| (l, r, false))?,
    };
    let or_head = |side| if str::is_empty(side) { "HEAD" } else { side };
    let (left, right) = (or_head(left), or_head(right));
    Some((left, right, both))
}

impl<'r> Selection<'r> {
    /// What `spec` selects: one revision and all that leads to it, `A..B`
    /// or `A...B`. `named` is how the revision was given, for an error.
    pub(crate) fn of(
        repo: &'r Repository,
        spec: &str,
        named: &str,
        first_parent: bool,
    ) -> Res<Selection<'r>> {
        let resolve = |rev: &str| -> Res<ObjectId> {
            let found = repo.rev_parse(rev)?;
            let oid = found.ok_or_else(|| {
                crate::git_settings::fatal(format!(
                    "ambiguous argument '{named}': unknown revision or path not in the working tree."
                ))
            })?;
            Ok(repo.peel(oid)?.0)
        };
        let mut graph = Graph::new(repo);
        let Some((left, right, both)) = sides(spec) else {
            return Ok(Selection {
                starts: vec![resolve(spec)?],
                within: None,
                graph,
            });
        };
        let (left, right) = (resolve(left)?, resolve(right)?);
        let mut within = limited(&mut graph, &[right], &[left], first_parent)?;
        let mut starts = vec![right];
        if both {
            within.extend(limited(&mut graph, &[left], &[right], first_parent)?);
            starts.insert(0, left);
        }
        Ok(Selection {
            starts,
            within: Some(within),
            graph,
        })
    }

    /// What is reachable from one of `starts` and from none of `left_out`.
    pub(crate) fn between(
        repo: &'r Repository,
        starts: Vec<ObjectId>,
        left_out: &[ObjectId],
        first_parent: bool,
    ) -> Res<Selection<'r>> {
        let mut graph = Graph::new(repo);
        let within = match left_out {
            [] => None,
            _ => Some(limited(&mut graph, &starts, left_out, first_parent)?),
        };
        Ok(Selection {
            starts,
            within,
            graph,
        })
    }

    /// The commits selected, newest first, each with the bytes of its
    /// object; of those only the ones `wanted` keeps and that change one
    /// of its paths, which are from the root of the tree, where there
    /// are any. At most as many as it sets.
    pub(crate) fn commits(self, wanted: &Wanted<'_>) -> Res<Vec<(ObjectId, Vec<u8>)>> {
        let mut shown = Vec::new();
        self.each(wanted, &mut |oid, data| shown.push((oid, data)))?;
        Ok(shown)
    }

    /// How many commits [`commits`](Self::commits) would give, none of
    /// them kept.
    pub(crate) fn count(self, wanted: &Wanted<'_>) -> Res<usize> {
        let mut count = 0;
        self.each(wanted, &mut |_, _| count += 1)?;
        Ok(count)
    }

    /// Hands each commit of [`commits`](Self::commits) to `show`.
    fn each(mut self, wanted: &Wanted<'_>, show: &mut dyn FnMut(ObjectId, Vec<u8>)) -> Res<()> {
        let (paths, graph) = (wanted.paths, &mut self.graph);
        let within = self.within.as_ref();
        let allowed = |oid: &ObjectId| within.is_none_or(|set| set.contains(oid));
        let mut queue: BinaryHeap<(i64, Reverse<u64>, ObjectId)> = BinaryHeap::new();
        let (mut seen, mut order) = (IdSet::default(), 0u64);
        for start in self.starts.iter().filter(|oid| allowed(oid)) {
            if seen.insert(*start) {
                order += 1;
                queue.push((graph.node(*start)?.date, Reverse(order), *start));
            }
        }
        let mut left = wanted.limit;
        while left > 0
            && let Some((_, _, oid)) = queue.pop()
        {
            // the object is handed on: nothing asks for it once more
            let node = graph.taken(oid)?;
            // every parent is followed unless the paths say which
            let (show_it, narrowed) = match paths.is_empty() {
                true => (true, None),
                false => {
                    let (show_it, follow) = changes(graph, &node, paths)?;
                    (show_it, Some(follow))
                }
            };
            let follow = narrowed.as_deref().unwrap_or(&node.parents);
            let followed = if wanted.first_parent { 1 } else { usize::MAX };
            for parent in follow
                .iter()
                .take(followed)
                .filter(|parent| allowed(parent))
            {
                if seen.insert(*parent) {
                    order += 1;
                    queue.push((graph.node(*parent)?.date, Reverse(order), *parent));
                }
            }
            if show_it && (wanted.keep)(&node.data, node.parents.len()) {
                show(oid, node.data);
                left -= 1;
            }
        }
        Ok(())
    }
}

/// Whether the commit `node` is shown in a log of `paths`, and the
/// parents the log goes on with.
fn changes(graph: &mut Graph, node: &Node, paths: &[String]) -> Res<(bool, Vec<ObjectId>)> {
    let mine = at_paths(graph.repo, node.tree, paths)?;
    if node.parents.is_empty() {
        return Ok((mine.iter().any(Option::is_some), Vec::new()));
    }
    for parent in &node.parents {
        let tree = graph.node(*parent)?.tree;
        if at_paths(graph.repo, tree, paths)? == mine {
            return Ok((false, vec![*parent]));
        }
    }
    Ok((true, node.parents.clone()))
}

/// What `tree` has at each of `paths`: the mode and id of the file or
/// the directory there.
fn at_paths(
    repo: &Repository,
    tree: Option<ObjectId>,
    paths: &[String],
) -> Res<Vec<Option<(u32, ObjectId)>>> {
    let Some(tree) = tree else {
        return Ok(vec![None; paths.len()]);
    };
    paths
        .iter()
        .map(|path| entry_at(repo, tree, path))
        .collect()
}

/// The entry at `path` in `tree`, the tree itself for the empty path.
fn entry_at(repo: &Repository, tree: ObjectId, path: &str) -> Res<Option<(u32, ObjectId)>> {
    let mut found = (0o040000, tree);
    for part in path.split('/').filter(|part| !part.is_empty()) {
        if found.0 != 0o040000 {
            return Ok(None);
        }
        let object = repo.read_object(&found.1)?;
        let object = object.ok_or_else(|| format!("tree {} missing", found.1))?;
        let Some(entry) = Tree::find(&object.data, repo.algo()?, part.as_bytes())? else {
            return Ok(None);
        };
        found = entry;
    }
    Ok(Some(found))
}
