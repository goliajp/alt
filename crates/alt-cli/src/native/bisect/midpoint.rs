//! The commit a bisect tests next, picked as git picks it: from the
//! candidates in the order git's walk from the bad commit takes them,
//! the first that reaches about half of them, else the one that comes
//! nearest; with commits skipped, the nearest that is not skipped, or
//! one away from them where the nearest is.

use std::collections::HashMap;

use alt_git_codec::ObjectId;

/// The candidates: each commit reachable from the bad one and from no
/// good one, with its parents, and the order git's walk from the bad
/// commit takes them in, newest first.
pub(super) struct Candidates<'a> {
    pub(super) graph: &'a HashMap<ObjectId, Vec<ObjectId>>,
    pub(super) walked: &'a [ObjectId],
}

/// What the pick comes to.
#[derive(Debug, PartialEq)]
pub(super) enum Picked {
    /// Test this commit; the commits git counts as reached where it says
    /// how many are left.
    Test(ObjectId, usize),
    /// The commit picked is the bad one: where some were skipped, those,
    /// in the order git lists them.
    Bad(Vec<ObjectId>),
}

impl Candidates<'_> {
    /// The pick for the bad commit `bad`, the commits `skipped` aside.
    pub(super) fn pick(&self, bad: ObjectId, skipped: &[ObjectId]) -> Picked {
        // git weighs them oldest first
        let list: Vec<ObjectId> = self.walked.iter().rev().copied().collect();
        let nr = list.len();
        let mut weights = HashMap::new();
        if skipped.is_empty() {
            let (best, weight) = self.weighed(&list, &mut weights, true);
            return match best == bad {
                true => Picked::Bad(Vec::new()),
                false => Picked::Test(best, weight),
            };
        }
        self.weighed(&list, &mut weights, false);
        let distance = |c: &ObjectId| weights[c].min(nr - weights[c]);
        let mut sorted = list.clone();
        sorted.sort_by(|a, b| distance(b).cmp(&distance(a)).then(a.cmp(b)));
        let reaches = weights[&sorted[0]];
        let (tried, left): (Vec<ObjectId>, Vec<ObjectId>) =
            sorted.iter().partition(|c| skipped.contains(c));
        let picked = match skipped.contains(&sorted[0]) {
            false => left.first().copied(),
            true => away(&left, bad),
        };
        match picked {
            Some(c) if c != bad => Picked::Test(c, reaches),
            _ => Picked::Bad(tried),
        }
    }

    /// The weight of each commit of `list`: how many candidates it
    /// reaches, itself among them; where `halfway` is asked for, the
    /// first commit found to reach about half of them, else the one that
    /// comes nearest, with its weight.
    fn weighed(
        &self,
        list: &[ObjectId],
        weights: &mut HashMap<ObjectId, usize>,
        halfway: bool,
    ) -> (ObjectId, usize) {
        let nr = list.len();
        let near = |w: usize| {
            let diff = (2 * w).abs_diff(nr);
            diff <= 1 || diff < nr / 1024
        };
        let inside = |c: &ObjectId| self.graph[c].iter().filter(|p| self.graph.contains_key(*p));
        let mut counted = 0;
        for c in list {
            if inside(c).count() == 0 {
                weights.insert(*c, 1);
                counted += 1;
            }
        }
        for c in list.iter().filter(|c| inside(c).count() > 1) {
            let w = reach_within(self.graph, *c);
            weights.insert(*c, w);
            if halfway && near(w) {
                return (*c, w);
            }
            counted += 1;
        }
        while counted < nr {
            for c in list {
                if weights.contains_key(c) {
                    continue;
                }
                let Some(w) = inside(c).find_map(|p| weights.get(p).copied()) else {
                    continue;
                };
                weights.insert(*c, w + 1);
                counted += 1;
                if halfway && near(w + 1) {
                    return (*c, w + 1);
                }
            }
        }
        let mut best = (list[0], 0, None);
        for c in list {
            let distance = weights[c].min(nr - weights[c]);
            if best.2.is_none_or(|d| distance > d) {
                best = (*c, weights[c], Some(distance));
            }
        }
        (best.0, best.1)
    }
}

const PRN_MODULO: u64 = 32768;

/// The commit of `left` git moves to away from the nearest one, which
/// is skipped: one picked as git's fixed sequence of numbers has it,
/// the one before where that is the bad commit.
fn away(left: &[ObjectId], bad: ObjectId) -> Option<ObjectId> {
    let count = left.len() as u64;
    let prn =
        ((count as u32).wrapping_mul(1103515245).wrapping_add(12345) / 65536) as u64 % PRN_MODULO;
    let index = (count * prn / PRN_MODULO) * sqrti(prn) / sqrti(PRN_MODULO);
    let index = index as usize;
    match left.get(index) {
        Some(&c) if c != bad => Some(c),
        Some(_) if index > 0 => Some(left[index - 1]),
        Some(_) => left.first().copied(),
        None => left.first().copied(),
    }
}

/// The square root git takes, in single-precision steps.
fn sqrti(val: u64) -> u64 {
    if val == 0 {
        return 0;
    }
    let val = val as f32;
    let mut x = val;
    loop {
        let y = (x + val / x) / 2.0;
        let d = (y - x).abs();
        x = y;
        if d < 0.5 {
            return x as u64;
        }
    }
}

/// How many commits of `graph` are reachable from `start`, itself included.
pub(super) fn reach_within(graph: &HashMap<ObjectId, Vec<ObjectId>>, start: ObjectId) -> usize {
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![start];
    while let Some(c) = stack.pop() {
        if !seen.insert(c) {
            continue;
        }
        stack.extend(graph[&c].iter().filter(|p| graph.contains_key(*p)));
    }
    seen.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> ObjectId {
        ObjectId::Sha1([n; 20])
    }

    /// A line of `n` candidates on a good commit, the newest the bad one.
    fn line(n: u8) -> (HashMap<ObjectId, Vec<ObjectId>>, Vec<ObjectId>) {
        let graph = (1..=n).map(|i| (id(i), vec![id(i - 1)])).collect();
        (graph, (1..=n).rev().map(id).collect())
    }

    #[test]
    fn a_line_is_cut_where_git_cuts_it() {
        // what git 2.56.1 tests first with c1 good and cN bad: the
        // candidates are c2 to cN
        for (n, tested, reaches) in [
            (2, 1, 1),
            (3, 2, 2),
            (4, 2, 2),
            (5, 2, 2),
            (6, 3, 3),
            (7, 3, 3),
        ] {
            let (graph, walked) = line(n);
            let picked = Candidates {
                graph: &graph,
                walked: &walked,
            }
            .pick(id(n), &[]);
            assert_eq!(picked, Picked::Test(id(tested), reaches), "{n}");
        }
    }

    #[test]
    fn a_skipped_commit_is_stepped_over_as_by_git() {
        // c1 good, c5 bad: c3 first, then c2, then c4, then none
        let (graph, walked) = line(4);
        let candidates = Candidates {
            graph: &graph,
            walked: &walked,
        };
        let (c2, c3, c4, c5) = (id(1), id(2), id(3), id(4));
        assert_eq!(candidates.pick(c5, &[]), Picked::Test(c3, 2));
        assert_eq!(candidates.pick(c5, &[c3]), Picked::Test(c2, 2));
        assert_eq!(candidates.pick(c5, &[c3, c2]), Picked::Test(c4, 2));
        let all = candidates.pick(c5, &[c3, c2, c4]);
        assert_eq!(all, Picked::Bad(vec![c3, c2, c4]));
    }

    #[test]
    fn git_s_square_root_is_kept() {
        assert_eq!(sqrti(PRN_MODULO), 181);
        assert_eq!(sqrti(0), 0);
        assert_eq!(sqrti(1), 1);
    }
}
