//! `alt bisect`: binary search for the commit that introduced a change, as
//! git does. While it runs, the workspace HEAD points at a scratch ref on the
//! commit being tested; `reset` puts HEAD back on the branch.

use super::checkout_recovery::CheckoutIntent;
use super::*;

mod run;
mod state;
pub(super) use state::BisectState;

/// Where the search stands after the latest verdict.
enum Next {
    /// Test this commit next; how many remain afterwards, roughly how many
    /// steps.
    Test(ObjectId, usize, u32),
    /// Only this commit can be the first bad one.
    Found(ObjectId),
    /// The first bad commit is among these, but they were all skipped.
    OnlySkipped(Vec<ObjectId>),
    /// Still waiting for a good and a bad commit.
    Waiting,
}

impl NativeRepo<'_> {
    /// `alt bisect start [<bad> [<good>...]]`.
    pub fn bisect_start(
        &mut self,
        bad: Option<&str>,
        good: &[String],
        out: &mut impl Write,
    ) -> Res<()> {
        self.ensure_no_merge_in_progress("bisect start")?;
        self.ensure_clean("bisect start")?;
        let branch = self.head_branch()?;
        if !branch.starts_with("refs/heads/") {
            return Err("bisect start: HEAD is not on a branch".into());
        }
        let tip = self
            .store
            .refs
            .resolve(&branch)?
            .ok_or("bisect start: the branch has no commits yet")?;
        let state = BisectState {
            branch: branch.clone(),
            bad: bad.map(|r| self.rev(r)).transpose()?,
            good: good.iter().map(|g| self.rev(g)).collect::<Res<_>>()?,
            ..Default::default()
        };

        // the checkout of the first commit to test is refused before
        // HEAD leaves the branch
        let next = self.bisect_next(&state)?;
        let looked = self.looked_test(&next, tip)?;
        let scratch = self.bisect_ref();
        let head_ref = self.head_ref.clone();
        self.commit_refs(
            "bisect",
            &[
                RefChange {
                    name: scratch.clone(),
                    old: None,
                    new: Some(RefTarget::Oid(tip)),
                },
                RefChange {
                    name: head_ref,
                    old: Some(RefTarget::Symbolic(branch)),
                    new: Some(RefTarget::Symbolic(scratch)),
                },
            ],
        )?;
        self.save_bisect_state(&state)?;
        self.bisect_step(&state, next, looked, out)?;
        Ok(())
    }

    /// The checkout of the commit `next` has tested from `at`, looked
    /// at as any checkout is before it is made, and before a verdict is
    /// kept or a ref moved; none where there is nothing to test. The
    /// workspace is locked from here to the end of the command.
    fn looked_test(&mut self, next: &Next, at: ObjectId) -> Res<Option<CheckoutIntent>> {
        let Next::Test(commit, ..) = next else {
            return Ok(None);
        };
        self.lock_workspace()?;
        self.ensure_clean("bisect")?;
        let (old, target) = (self.commit_entries(at)?, self.commit_entries(*commit)?);
        let looked = self.looked_checkout(&old, &target)?;
        #[cfg(debug_assertions)]
        crate::crash::held("bisect-looked");
        Ok(Some(looked))
    }

    /// `alt bisect good|bad|skip [<rev>...]`: record a verdict (on the
    /// commit being tested when no revision is given) and move on.
    pub fn bisect_mark(&mut self, verdict: &str, revs: &[String], out: &mut impl Write) -> Res<()> {
        self.mark(verdict, revs, out)?;
        Ok(())
    }

    fn mark(&mut self, verdict: &str, revs: &[String], out: &mut impl Write) -> Res<Next> {
        let mut state = self.bisect_state()?.ok_or_else(|| {
            format!("bisect {verdict}: no bisect in progress; run `alt bisect start`")
        })?;
        let commits = if revs.is_empty() {
            vec![self.bisect_head()?]
        } else {
            revs.iter().map(|r| self.rev(r)).collect::<Res<Vec<_>>>()?
        };
        match verdict {
            "bad" => {
                if commits.len() > 1 {
                    return Err("bisect bad: only one commit can be bad".into());
                }
                state.bad = Some(commits[0]);
            }
            "good" => state.good.extend(commits),
            "skip" => state.skip.extend(commits),
            _ => unreachable!("the caller passes one of three verdicts"),
        }
        let next = self.bisect_next(&state)?;
        let still = "the bisection is still in progress, and this verdict of it is not kept: \
                     `alt bisect reset` gives the bisection up";
        let at = self.bisect_head()?;
        let looked = self.looked_test(&next, at);
        let looked = looked.map_err(|refused| said::hinted(refused, still))?;
        self.save_bisect_state(&state)?;
        self.bisect_step(&state, next, looked, out)
    }

    /// `alt bisect reset`: end the session and put HEAD back on the branch.
    pub fn bisect_reset(&mut self, out: &mut impl Write) -> Res<()> {
        let state = self
            .bisect_state()?
            .ok_or("bisect reset: no bisect in progress")?;
        let at = self.bisect_head()?;
        self.ensure_clean("bisect reset")?;
        let tip = self
            .store
            .refs
            .resolve(&state.branch)?
            .ok_or("bisect reset: the branch is gone")?;
        let old = self.commit_entries(at)?;
        let target = self.commit_entries(tip)?;
        self.checkout(&old, &target)?;
        let scratch = self.bisect_ref();
        let head_ref = self.head_ref.clone();
        self.commit_refs(
            "bisect",
            &[
                RefChange {
                    name: head_ref,
                    old: Some(RefTarget::Symbolic(scratch.clone())),
                    new: Some(RefTarget::Symbolic(state.branch.clone())),
                },
                RefChange {
                    name: scratch,
                    old: Some(RefTarget::Oid(at)),
                    new: None,
                },
            ],
        )?;
        crate::durable::remove_file(self.bisect_state_path())?;
        let short = state
            .branch
            .strip_prefix("refs/heads/")
            .unwrap_or(&state.branch);
        writeln!(out, "Switched to branch '{short}'")?;
        Ok(())
    }

    /// Makes the checkout `looked` of `commit`, which is to be tested,
    /// and puts the scratch ref there.
    fn test(&mut self, commit: ObjectId, looked: CheckoutIntent) -> Res<()> {
        let at = self.bisect_head()?;
        self.record_and_checkout(looked)?;
        let moved = RefChange {
            name: self.bisect_ref(),
            old: Some(RefTarget::Oid(at)),
            new: Some(RefTarget::Oid(commit)),
        };
        self.commit_refs("bisect", &[moved])?;
        Ok(())
    }

    /// Makes the checkout `looked` of the commit `next` has tested, and
    /// reports as git does.
    fn bisect_step(
        &mut self,
        state: &BisectState,
        next: Next,
        looked: Option<CheckoutIntent>,
        out: &mut impl Write,
    ) -> Res<Next> {
        match &next {
            Next::Waiting => {
                let missing = match (state.bad, state.good.is_empty()) {
                    (None, true) => "good and bad commits",
                    (None, false) => "a bad commit, 1 good commit known",
                    _ => "good commit(s), bad commit known",
                };
                writeln!(out, "status: waiting for {missing}")?;
            }
            Next::Found(c) => {
                writeln!(out, "{c} is the first bad commit")?;
                writeln!(out, "[{c}] {}", self.subject(*c)?)?;
            }
            Next::OnlySkipped(cs) => {
                writeln!(
                    out,
                    "There are only 'skip'ped commits left to test.\n\
                     The first bad commit could be any of:"
                )?;
                for c in cs {
                    writeln!(out, "{c}")?;
                }
                writeln!(out, "We cannot bisect more!")?;
            }
            Next::Test(c, left, steps) => {
                self.test(*c, looked.ok_or("bisect: a test that was not looked at")?)?;
                let s = |n: usize| if n == 1 { "" } else { "s" };
                writeln!(
                    out,
                    "Bisecting: {left} revision{} left to test after this (roughly {steps} step{})",
                    s(*left),
                    s(*steps as usize)
                )?;
                writeln!(out, "[{c}] {}", self.subject(*c)?)?;
            }
        }
        Ok(next)
    }

    /// git's bisection: among commits reachable from the bad one but from no
    /// good one, test the one whose ancestors inside that set come closest
    /// to half of it.
    fn bisect_next(&self, state: &BisectState) -> Res<Next> {
        let Some(bad) = state.bad else {
            return Ok(Next::Waiting);
        };
        if state.good.is_empty() {
            return Ok(Next::Waiting);
        }
        let good = self.ancestry(&state.good)?;
        let graph: std::collections::HashMap<ObjectId, Vec<ObjectId>> = self
            .ancestry(&[bad])?
            .into_iter()
            .filter(|(c, _)| !good.contains_key(c))
            .collect();
        let all = graph.len();
        if all == 1 {
            return Ok(Next::Found(bad));
        }
        let mut best: Option<(usize, i64, ObjectId, usize)> = None;
        for &c in graph.keys() {
            if c == bad || state.skip.contains(&c) {
                continue;
            }
            let reach = reach_within(&graph, c);
            let score = reach.min(all - reach);
            let when = self.committer_date(c)?;
            let key = (score, when, c, reach);
            // highest score; on a tie, as git, the side reaching fewer
            // candidates, then the newest, then the smallest oid
            let rank = |k: &(usize, i64, ObjectId, usize)| {
                (k.0, std::cmp::Reverse(k.3), k.1, std::cmp::Reverse(k.2))
            };
            if best.as_ref().is_none_or(|b| rank(&key) > rank(b)) {
                best = Some(key);
            }
        }
        match best {
            Some((_, _, c, reach)) => Ok(Next::Test(c, all - reach - 1, estimate_steps(all))),
            None => {
                let mut left: Vec<ObjectId> = graph.keys().copied().collect();
                left.sort();
                Ok(Next::OnlySkipped(left))
            }
        }
    }

    pub(super) fn rev(&self, r: &str) -> Res<ObjectId> {
        let repo = self.store.git_view()?;
        Ok(repo
            .rev_parse(&pathspec::at_head(&self.head_ref, r))?
            .ok_or_else(|| format!("bad revision '{r}'"))?)
    }

    fn subject(&self, c: ObjectId) -> Res<String> {
        let obj = self.store.odb.get(&c)?.ok_or("commit missing from store")?;
        let commit = alt_git_codec::Commit::parse(&obj.data)?;
        Ok(String::from_utf8_lossy(commit.message())
            .lines()
            .next()
            .unwrap_or("")
            .to_owned())
    }

    fn committer_date(&self, c: ObjectId) -> Res<i64> {
        let obj = self.store.odb.get(&c)?.ok_or("commit missing from store")?;
        Ok(alt_git_codec::Commit::parse(&obj.data)?
            .committer_date()
            .unwrap_or(0))
    }
}

/// How many commits of `graph` are reachable from `start`, itself included.
fn reach_within(
    graph: &std::collections::HashMap<ObjectId, Vec<ObjectId>>,
    start: ObjectId,
) -> usize {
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

/// git's estimate of the steps left for `all` candidates.
fn estimate_steps(all: usize) -> u32 {
    if all < 3 {
        return 0;
    }
    let n = usize::BITS - 1 - all.leading_zeros();
    let e = 1usize << n;
    let x = all - e;
    if e < 3 * x { n } else { n - 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_estimates_match_git() {
        // values git's estimate_bisect_steps gives
        for (all, steps) in [
            (1, 0),
            (2, 0),
            (3, 1),
            (4, 1),
            (5, 1),
            (6, 2),
            (8, 2),
            (11, 3),
            (16, 3),
            (100, 6),
        ] {
            assert_eq!(estimate_steps(all), steps, "all={all}");
        }
    }
}
