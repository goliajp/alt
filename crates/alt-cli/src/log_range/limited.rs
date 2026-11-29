//! The commits a range leaves: those that lead to one side and not to
//! the other.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use alt_git_codec::ObjectId;
use alt_hash::IdSet;

use super::{Graph, Res};

/// How many commits a walk goes on for once it seems to be done.
const SLOP: u32 = 5;

/// The commits a walk has yet to take, the latest first, and how many of
/// them are not left out.
#[derive(Default)]
struct Waiting {
    queue: BinaryHeap<(i64, Reverse<u64>, ObjectId)>,
    queued: IdSet<ObjectId>,
    seen: IdSet<ObjectId>,
    left_out: IdSet<ObjectId>,
    order: u64,
    /// those queued that are not left out
    kept: usize,
}

impl Waiting {
    /// Queues `commit` unless it was queued before.
    fn push(&mut self, graph: &mut Graph, commit: ObjectId) -> Res<()> {
        if self.seen.insert(commit) {
            self.order += 1;
            let date = graph.node(commit)?.date;
            self.queue.push((date, Reverse(self.order), commit));
            self.queued.insert(commit);
            self.kept += usize::from(!self.left_out.contains(&commit));
        }
        Ok(())
    }

    fn pop(&mut self) -> Option<(i64, ObjectId)> {
        let (date, _, commit) = self.queue.pop()?;
        self.queued.remove(&commit);
        self.kept -= usize::from(!self.left_out.contains(&commit));
        Some((date, commit))
    }

    /// Leaves `commit` out; whether it was not left out before.
    fn leave_out(&mut self, commit: ObjectId) -> bool {
        let new = self.left_out.insert(commit);
        if new && self.queued.contains(&commit) {
            self.kept -= 1;
        }
        new
    }
}

/// The commits reachable from one of `include` and from none of `exclude`;
/// with `first_parent`, reachable by the first parent of each commit
/// alone, as git follows what it lists.
pub(crate) fn limited(
    graph: &mut Graph,
    include: &[ObjectId],
    exclude: &[ObjectId],
    first_parent: bool,
) -> Res<IdSet<ObjectId>> {
    let mut waiting = Waiting::default();
    waiting.left_out.extend(exclude.iter().copied());
    for &start in include.iter().chain(exclude) {
        waiting.push(graph, start)?;
    }
    let (mut kept, mut last, mut slop) = (Vec::new(), i64::MAX, SLOP);
    while let Some((date, oid)) = waiting.pop() {
        let parents = graph.node(oid)?.parents.clone();
        if !waiting.left_out.contains(&oid) {
            let followed = if first_parent { 1 } else { parents.len() };
            for parent in parents.into_iter().take(followed) {
                waiting.push(graph, parent)?;
            }
            (last, slop) = (date, SLOP);
            kept.push(oid);
            continue;
        }
        graph.left_out(&oid);
        // left out with every commit read so far that it leads to
        let mut below = parents.clone();
        while let Some(commit) = below.pop() {
            if waiting.leave_out(commit) {
                graph.left_out(&commit);
                if let Some(read) = graph.nodes.get(&commit) {
                    below.extend(read.parents.iter().copied());
                }
            }
        }
        for parent in parents {
            waiting.push(graph, parent)?;
        }
        slop = match waiting.queue.peek() {
            None => 0,
            Some((next, ..)) if last <= *next || waiting.kept > 0 => SLOP,
            Some(_) => slop - 1,
        };
        if slop == 0 {
            break;
        }
    }
    kept.retain(|oid| !waiting.left_out.contains(oid));
    Ok(kept.into_iter().collect())
}
