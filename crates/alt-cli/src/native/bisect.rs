//! `alt bisect`: binary search for the commit that introduced a change, as
//! git does. While it runs, the workspace HEAD points at a scratch ref on the
//! commit being tested; `reset` puts HEAD back where it was.

use super::checkout_recovery::CheckoutIntent;
use super::*;

mod found;
mod midpoint;
mod reset;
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
    /// The bad commit was marked good as well.
    Both(ObjectId),
    /// Still waiting for a good and a bad commit.
    Waiting,
}

impl Next {
    /// The exit code git ends with where the search stands so: 2 where
    /// only skipped commits are left, 1 where the bad one is good too.
    fn code(&self) -> u8 {
        match self {
            Next::OnlySkipped(_) => 2,
            Next::Both(_) => 1,
            _ => 0,
        }
    }
}

impl NativeRepo<'_> {
    /// `alt bisect start [<bad> [<good>...]]`.
    pub fn bisect_start(
        &mut self,
        bad: Option<&str>,
        good: &[String],
        out: &mut impl Write,
    ) -> Res<u8> {
        self.ensure_no_merge_in_progress("bisect start")?;
        self.ensure_clean("bisect start")?;
        if self.bisect_in_progress() {
            return Err("bisect start: a bisect is already in progress".into());
        }
        let branch = self.head_branch()?;
        let tip = self
            .store
            .refs
            .resolve(&branch)?
            .ok_or("bisect start: the branch has no commits yet")?;
        // a detached HEAD is kept by its commit, as git's BISECT_START has it
        let detached = branch == self.head_ref;
        let state = BisectState {
            branch: match detached {
                true => tip.to_string(),
                false => branch.clone(),
            },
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
        if looked.is_some() {
            self.plan_bisect_state(&BisectState {
                branch: state.branch.clone(),
                ..Default::default()
            })?;
        } else {
            self.plan_bisect_state(&state)?;
        }
        self.commit_refs_only(
            "bisect",
            &[
                RefChange {
                    name: scratch.clone(),
                    old: None,
                    new: Some(RefTarget::Oid(tip)),
                },
                RefChange {
                    name: head_ref,
                    old: Some(match detached {
                        true => RefTarget::Oid(tip),
                        false => RefTarget::Symbolic(branch),
                    }),
                    new: Some(RefTarget::Symbolic(scratch)),
                },
            ],
        )?;
        Ok(self.bisect_step(&state, next, looked, out)?.code())
    }

    /// The checkout of the commit `next` has tested from `at`, looked
    /// at as any checkout is before it is made, and before a verdict is
    /// kept or a ref moved; none where there is nothing to test.
    fn looked_test(&mut self, next: &Next, at: ObjectId) -> Res<Option<CheckoutIntent>> {
        let Next::Test(commit, ..) = next else {
            return Ok(None);
        };
        self.ensure_clean("bisect")?;
        let (old, target) = (self.commit_entries(at)?, self.commit_entries(*commit)?);
        Ok(Some(self.looked_checkout(&old, &target)?))
    }

    /// `alt bisect good|bad|skip [<rev>...]`: record a verdict (on the
    /// commit being tested when no revision is given) and move on.
    pub fn bisect_mark(&mut self, verdict: &str, revs: &[String], out: &mut impl Write) -> Res<u8> {
        Ok(self.mark(verdict, revs, out)?.code())
    }

    fn mark(&mut self, verdict: &str, revs: &[String], out: &mut impl Write) -> Res<Next> {
        let mut state = self.bisect_state()?.ok_or_else(|| {
            format!("bisect {verdict}: no bisect in progress; run `alt bisect start`")
        })?;
        let at = self.bisect_checkout()?;
        let commits = if revs.is_empty() {
            vec![at]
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
        let looked = self.looked_test(&next, at);
        let looked = looked.map_err(|refused| said::hinted(refused, still))?;
        self.bisect_step(&state, next, looked, out)
    }

    /// Makes the checkout `looked` of `commit`, which is to be tested,
    /// and puts the scratch ref there.
    fn test(&mut self, commit: ObjectId, looked: CheckoutIntent) -> Res<()> {
        let scratch = self.bisect_ref();
        let head = self.store.refs.get(&self.head_ref).cloned();
        let held = RefTarget::Symbolic(scratch.clone());
        let at = self.store.refs.get(&scratch).cloned();
        let moved = RefChange {
            name: scratch,
            old: at,
            new: Some(RefTarget::Oid(commit)),
        };
        let retargeted = (head.as_ref() != Some(&held)).then(|| RefChange {
            name: self.head_ref.clone(),
            old: head,
            new: Some(held),
        });
        let refs: Vec<_> = std::iter::once(moved).chain(retargeted).collect();
        self.commit_prepared_checkout("bisect", &refs, looked)?;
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
        self.plan_bisect_state(state)?;
        if !matches!(next, Next::Test(..)) {
            self.settle_state()?;
            self.apply_state(true)?;
        }
        match &next {
            Next::Waiting => {
                let missing = match (state.bad, state.good.len()) {
                    (None, 0) => "both 'good' and 'bad' commits".to_owned(),
                    (None, 1) => "'bad' commit, 1 'good' commit known".to_owned(),
                    (None, n) => format!("'bad' commit, {n} 'good' commits known"),
                    _ => "'good' commit(s), 'bad' commit known".to_owned(),
                };
                writeln!(out, "status: waiting for {missing}")?;
            }
            Next::Found(c) => self.say_first_bad(*c, out)?,
            Next::OnlySkipped(cs) => {
                writeln!(
                    out,
                    "There are only 'skip'ped commits left to test.\n\
                     The first 'bad' commit could be any of:"
                )?;
                for c in cs {
                    writeln!(out, "{c}")?;
                }
                writeln!(out, "We cannot bisect more!")?;
            }
            Next::Both(c) => writeln!(out, "{c} was both 'good' and 'bad'")?,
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
    /// good one, the one [`midpoint`] picks.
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
        if graph.is_empty() {
            return Ok(Next::Both(bad));
        }
        let walked = self.walked_within(bad, &graph)?;
        let candidates = midpoint::Candidates {
            graph: &graph,
            walked: &walked,
        };
        let all = graph.len();
        Ok(match candidates.pick(bad, &state.skip) {
            midpoint::Picked::Test(c, reaches) => {
                Next::Test(c, all - reaches - 1, estimate_steps(all))
            }
            midpoint::Picked::Bad(tried) if tried.is_empty() => Next::Found(bad),
            midpoint::Picked::Bad(mut tried) => {
                tried.push(bad);
                Next::OnlySkipped(tried)
            }
        })
    }

    /// The commits of `graph` in the order git's walk from `bad` takes
    /// them: by date, the newest first, those of one date as they came.
    fn walked_within(
        &self,
        bad: ObjectId,
        graph: &std::collections::HashMap<ObjectId, Vec<ObjectId>>,
    ) -> Res<Vec<ObjectId>> {
        let mut walked = Vec::with_capacity(graph.len());
        for next in self.store.git_view()?.rev_walk(bad)? {
            let (c, _) = next?;
            if graph.contains_key(&c) {
                walked.push(c);
            }
            if walked.len() == graph.len() {
                break;
            }
        }
        Ok(walked)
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
