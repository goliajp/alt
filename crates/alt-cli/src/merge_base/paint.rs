//! Common ancestors found as git finds them: the commits are gone
//! through from the latest back, each marked with the sides that lead to
//! it, and no further than where every commit left is below a common
//! one. What the two sides do not share is all that is read.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use alt_git_codec::ObjectId;
use alt_hash::IdMap;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// What reads the parents and the date of a commit.
pub(crate) type Read<'a> = dyn FnMut(&ObjectId) -> Res<(Vec<ObjectId>, i64)> + 'a;

const ONE: u8 = 1;
const OTHER: u8 = 2;
/// below a common ancestor
const STALE: u8 = 4;
const RESULT: u8 = 8;
const QUEUED: u8 = 16;

/// What is known of a commit: its parents and date once it is read, and
/// its marks.
#[derive(Default)]
struct Painted {
    parents: Vec<ObjectId>,
    date: i64,
    marks: u8,
}

struct Paint<'a, 'r> {
    read: &'a mut Read<'r>,
    commits: IdMap<ObjectId, Painted>,
    queue: BinaryHeap<(i64, Reverse<u64>, ObjectId)>,
    order: u64,
    /// how many of the commits queued are not stale
    fresh: usize,
}

impl Paint<'_, '_> {
    fn marks(&self, commit: &ObjectId) -> u8 {
        self.commits.get(commit).map_or(0, |known| known.marks)
    }

    /// Adds `marks` to those of `commit`, which is gone through, or gone
    /// through once more, where that gives it a mark it had not.
    fn mark(&mut self, commit: ObjectId, marks: u8) -> Res<()> {
        let known = match self.commits.get_mut(&commit) {
            Some(known) => known,
            None => {
                let (parents, date) = (self.read)(&commit)?;
                let read = Painted {
                    parents,
                    date,
                    marks: 0,
                };
                self.commits.entry(commit).or_insert(read)
            }
        };
        let had = known.marks;
        if had & marks == marks {
            return Ok(());
        }
        let now = had | marks;
        known.marks = now | QUEUED;
        if had & QUEUED == 0 {
            self.order += 1;
            self.queue.push((known.date, Reverse(self.order), commit));
            self.fresh += usize::from(now & STALE == 0);
        } else if had & STALE == 0 && now & STALE != 0 {
            self.fresh -= 1;
        }
        Ok(())
    }

    /// Goes through the commits until all that is left is stale, or
    /// until `done` says so of the commits so far; the common ancestors met.
    fn run(&mut self, done: &dyn Fn(&Self) -> bool) -> Res<Vec<ObjectId>> {
        let mut results = Vec::new();
        while self.fresh > 0 && !done(self) {
            let Some((_, _, commit)) = self.queue.pop() else {
                break;
            };
            let known = self.commits.get_mut(&commit).expect("queued once read");
            let marks = known.marks & !QUEUED;
            self.fresh -= usize::from(marks & STALE == 0);
            let mut passed = marks & (ONE | OTHER | STALE);
            known.marks = marks;
            if passed == ONE | OTHER {
                if marks & RESULT == 0 {
                    results.push(commit);
                }
                known.marks = marks | RESULT;
                // what a common ancestor leads back to is no best one
                passed |= STALE;
            }
            // taken out while the parents are marked, and put back
            let parents = std::mem::take(&mut known.parents);
            for parent in &parents {
                self.mark(*parent, passed)?;
            }
            self.commits.get_mut(&commit).expect("still there").parents = parents;
        }
        Ok(results)
    }
}

fn paint<'a, 'r>(
    read: &'a mut Read<'r>,
    ones: &[ObjectId],
    others: &[ObjectId],
) -> Res<Paint<'a, 'r>> {
    let mut paint = Paint {
        read,
        commits: IdMap::default(),
        queue: BinaryHeap::new(),
        order: 0,
        fresh: 0,
    };
    for one in ones {
        paint.mark(*one, ONE)?;
    }
    for other in others {
        paint.mark(*other, OTHER)?;
    }
    Ok(paint)
}

/// The best common ancestors of the commits `ones` and the commits
/// `others`: those no other common ancestor descends from.
pub(crate) fn merge_bases(
    read: &mut Read,
    ones: &[ObjectId],
    others: &[ObjectId],
) -> Res<Vec<ObjectId>> {
    let mut painted = paint(read, ones, others)?;
    let found = painted.run(&|_| false)?;
    let stale = |commit: &ObjectId| painted.marks(commit) & STALE != 0;
    let mut bases: Vec<ObjectId> = found.into_iter().filter(|c| !stale(c)).collect();
    if bases.len() < 2 {
        return Ok(bases);
    }
    // the dates commits carry are not always in the order of the
    // history: one of them may still lead to another
    let mut redundant = vec![false; bases.len()];
    for at in 0..bases.len() {
        if redundant[at] {
            continue;
        }
        let rest = |other: &usize| *other != at && !redundant[*other];
        let rest: Vec<usize> = (0..bases.len()).filter(rest).collect();
        let others: Vec<ObjectId> = rest.iter().map(|other| bases[*other]).collect();
        let mut painted = paint(read, &[bases[at]], &others)?;
        painted.run(&|_| false)?;
        let marks = |commit: &ObjectId| painted.marks(commit);
        if marks(&bases[at]) & OTHER != 0 {
            redundant[at] = true;
        }
        for other in rest {
            if marks(&bases[other]) & ONE != 0 {
                redundant[other] = true;
            }
        }
    }
    let mut kept = redundant.iter();
    bases.retain(|_| !kept.next().copied().unwrap_or(false));
    Ok(bases)
}

/// Whether `old` is `new` or leads to it.
pub(crate) fn is_ancestor(read: &mut Read, old: ObjectId, new: ObjectId) -> Res<bool> {
    if old == new {
        return Ok(true);
    }
    let mut painted = paint(read, &[old], &[new])?;
    painted.run(&|so_far| so_far.marks(&old) & OTHER != 0)?;
    Ok(painted.marks(&old) & OTHER != 0)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// A history by number: each commit with its parents and its date.
    fn history(commits: &[(u8, &[u8], i64)]) -> impl FnMut(&ObjectId) -> Res<(Vec<ObjectId>, i64)> {
        let known: HashMap<ObjectId, (Vec<ObjectId>, i64)> = commits
            .iter()
            .map(|(id, parents, date)| {
                (oid(*id), (parents.iter().map(|p| oid(*p)).collect(), *date))
            })
            .collect();
        let mut read = 0;
        move |commit| {
            read += 1;
            assert!(read < 1000, "the walk does not end");
            Ok(known[commit].clone())
        }
    }

    fn oid(id: u8) -> ObjectId {
        format!("{id:040x}").parse().unwrap()
    }

    #[test]
    fn the_best_common_ancestors_are_those_none_descends_from() {
        // 1 - 2 - 3 - 5      6 merges 3 and 4
        //      \\   \\
        //       4 -- 6
        let commits: &[(u8, &[u8], i64)] = &[
            (1, &[], 10),
            (2, &[1], 20),
            (3, &[2], 30),
            (4, &[2], 40),
            (5, &[3], 50),
            (6, &[3, 4], 60),
        ];
        let mut read = history(commits);
        let bases =
            |read: &mut Read, a: u8, b: u8| merge_bases(read, &[oid(a)], &[oid(b)]).unwrap();
        assert_eq!(bases(&mut read, 5, 6), [oid(3)]);
        assert_eq!(bases(&mut read, 5, 4), [oid(2)]);
        assert_eq!(bases(&mut read, 6, 6), [oid(6)]);
        assert_eq!(bases(&mut read, 3, 6), [oid(3)]);
        assert!(is_ancestor(&mut read, oid(2), oid(6)).unwrap());
        assert!(is_ancestor(&mut read, oid(4), oid(6)).unwrap());
        assert!(!is_ancestor(&mut read, oid(5), oid(6)).unwrap());
        assert!(!is_ancestor(&mut read, oid(6), oid(3)).unwrap());
    }

    #[test]
    fn a_criss_cross_has_two_and_dates_out_of_order_do_not_add_one() {
        // 1 - 2 - 4      4 and 5 each merge 2 and 3
        //  \\   X
        //   3 - 5
        let commits: &[(u8, &[u8], i64)] = &[
            (1, &[], 10),
            (2, &[1], 20),
            (3, &[1], 30),
            (4, &[2, 3], 40),
            (5, &[3, 2], 50),
        ];
        let mut read = history(commits);
        let mut bases = merge_bases(&mut read, &[oid(4)], &[oid(5)]).unwrap();
        bases.sort();
        assert_eq!(bases, [oid(2), oid(3)]);
        // 2 carries a date later than its children: it is still below 3
        let skewed: &[(u8, &[u8], i64)] = &[
            (1, &[], 10),
            (2, &[1], 90),
            (3, &[2], 30),
            (4, &[3], 40),
            (5, &[3], 50),
            (6, &[2, 5], 60),
        ];
        let mut read = history(skewed);
        assert_eq!(
            merge_bases(&mut read, &[oid(4)], &[oid(6)]).unwrap(),
            [oid(3)]
        );
    }

    #[test]
    fn what_the_two_do_not_share_is_all_that_is_read() {
        // a long line, and two short ones that part from its end
        let mut commits: Vec<(u8, Vec<u8>, i64)> = vec![(1, vec![], 1)];
        commits.extend((2..=100).map(|id| (id, vec![id - 1], i64::from(id))));
        commits.push((101, vec![100], 101));
        commits.push((102, vec![100], 102));
        let commits: Vec<(u8, &[u8], i64)> = commits
            .iter()
            .map(|(id, parents, date)| (*id, &parents[..], *date))
            .collect();
        let known = history(&commits);
        let read = std::cell::Cell::new(0);
        let mut known = known;
        let mut counted = |commit: &ObjectId| {
            read.set(read.get() + 1);
            known(commit)
        };
        assert_eq!(
            merge_bases(&mut counted, &[oid(101)], &[oid(102)]).unwrap(),
            [oid(100)]
        );
        assert!(read.get() <= 4, "{}", read.get());
        read.set(0);
        assert!(!is_ancestor(&mut counted, oid(101), oid(102)).unwrap());
        assert!(read.get() <= 4, "{}", read.get());
    }
}
