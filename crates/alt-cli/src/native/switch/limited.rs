//! git's limited revision walk: the commits reachable from some tips and
//! from none of the others, in the order git lists them. A checkout that
//! leaves commits behind takes them from it.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use super::super::*;

/// How many commits older than the last listed one git still reads, in
/// case a clock went wrong, before it takes the rest for uninteresting.
const SLOP: u32 = 5;

/// A commit waiting in the queue: the newest first, and of two as new,
/// the one queued first.
struct Queued {
    date: i64,
    order: u64,
    commit: ObjectId,
}

impl PartialEq for Queued {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Queued {}
impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Queued {
    fn cmp(&self, other: &Self) -> Ordering {
        self.date
            .cmp(&other.date)
            .then_with(|| other.order.cmp(&self.order))
    }
}

/// What the walk knows of a commit it has read.
struct Read {
    parents: Vec<ObjectId>,
    uninteresting: bool,
}

struct Walk<'a, 'r> {
    repo: &'a NativeRepo<'r>,
    read: HashMap<ObjectId, Read>,
    queue: BinaryHeap<Queued>,
    order: u64,
}

impl Walk<'_, '_> {
    /// Queues `commit` where it was not seen yet, marked as `uninteresting`.
    fn put(&mut self, commit: ObjectId, uninteresting: bool) -> Res<()> {
        if let Some(read) = self.read.get_mut(&commit) {
            if uninteresting && !read.uninteresting {
                self.mark(commit);
            }
            return Ok(());
        }
        let object = self.repo.store.odb.get(&commit)?;
        let object = object.ok_or("commit missing from store")?;
        let parsed = alt_git_codec::Commit::parse(&object.data)?;
        let parents: Vec<ObjectId> = parsed.parents().collect();
        let date = parsed.committer_date().unwrap_or(0);
        self.read.insert(
            commit,
            Read {
                parents,
                uninteresting,
            },
        );
        self.order += 1;
        let order = self.order;
        self.queue.push(Queued {
            date,
            order,
            commit,
        });
        Ok(())
    }

    /// Marks `commit` and what the walk has read of its ancestry as
    /// uninteresting, as git's mark_parents_uninteresting does.
    fn mark(&mut self, commit: ObjectId) {
        let mut stack = vec![commit];
        while let Some(at) = stack.pop() {
            let Some(read) = self.read.get_mut(&at) else {
                continue;
            };
            if read.uninteresting && at != commit {
                continue;
            }
            read.uninteresting = true;
            stack.extend(read.parents.iter().copied());
        }
    }

    /// Whether anything queued may still be interesting: git's
    /// still_interesting, which reads `slop` more commits older than
    /// `date`, the last listed.
    fn still(&self, date: i64, slop: u32) -> u32 {
        let Some(next) = self.queue.peek() else {
            return 0;
        };
        if date <= next.date {
            return SLOP;
        }
        let interesting = self
            .queue
            .iter()
            .any(|q| !self.read[&q.commit].uninteresting);
        match interesting {
            true => SLOP,
            false => slop.saturating_sub(1),
        }
    }
}

impl NativeRepo<'_> {
    /// The commits reachable from the `tips` that are not `uninteresting`
    /// and from none that are, in git's order: by commit date, the newest
    /// first, as `git rev-list` lists them where a tip is excluded. The
    /// walk ends once every commit waiting is reached from an excluded
    /// tip, and git's few older ones after that are read.
    pub(in crate::native) fn limited_walk(&self, tips: &[(ObjectId, bool)]) -> Res<Vec<ObjectId>> {
        let mut walk = Walk {
            repo: self,
            read: HashMap::new(),
            queue: BinaryHeap::new(),
            order: 0,
        };
        for &(tip, uninteresting) in tips {
            walk.put(tip, uninteresting)?;
        }
        let (mut listed, mut date, mut slop) = (Vec::new(), i64::MAX, SLOP);
        while let Some(Queued {
            date: at, commit, ..
        }) = walk.queue.pop()
        {
            let read = &walk.read[&commit];
            let (parents, uninteresting) = (read.parents.clone(), read.uninteresting);
            for parent in parents {
                walk.put(parent, uninteresting)?;
            }
            if uninteresting {
                walk.mark(commit);
                slop = walk.still(date, slop);
                if slop == 0 {
                    break;
                }
                continue;
            }
            date = at;
            listed.push(commit);
        }
        listed.retain(|commit| !walk.read[commit].uninteresting);
        Ok(listed)
    }
}
