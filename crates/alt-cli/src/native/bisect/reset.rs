//! `alt bisect reset`: the end of a bisect, back where it began.

use alt_repo::symbolic::HeadAt;

use super::super::*;

impl NativeRepo<'_> {
    /// `alt bisect reset`: end the session and put HEAD back where it
    /// was, on the branch or detached at the commit, and say so as the
    /// checkout git's reset runs does.
    pub fn bisect_reset(&mut self, out: &mut impl Write) -> Res<()> {
        let state = self
            .bisect_state()?
            .ok_or("bisect reset: no bisect in progress")?;
        let at = self.bisect_checkout()?;
        self.ensure_clean("bisect reset")?;
        let held = self.head_at()?;
        let (target, tip) = self.bisect_return(&state)?;
        let (old, entries) = (self.commit_entries(at)?, self.commit_entries(tip)?);
        let checkout = self.looked_checkout(&old, &entries)?;
        let scratch = self.bisect_ref();
        let head = self.store.refs.get(&self.head_ref).cloned();
        let moved = (head.as_ref() != Some(&target)).then(|| RefChange {
            name: self.head_ref.clone(),
            old: head,
            new: Some(target),
        });
        let dropped = self.store.refs.get(&scratch).cloned().map(|at| RefChange {
            name: scratch,
            old: Some(at),
            new: None,
        });
        let refs: Vec<_> = moved.into_iter().chain(dropped).collect();
        self.plan_state("BISECT_STATE", None)?;
        if refs.is_empty() {
            self.record_and_checkout(checkout)?;
            self.settle_state()?;
        } else {
            self.commit_prepared_checkout("bisect", &refs, checkout)?;
        }
        let mut said = match held {
            Some(HeadAt::Detached(was)) if was != tip => {
                self.described("Previous HEAD position was", was)?
            }
            _ => String::new(),
        };
        let Some(short) = state.branch.strip_prefix("refs/heads/") else {
            said.push_str(&self.described("HEAD is now at", tip)?);
            return Ok(crate::diagnostics::emit(said.as_bytes())?);
        };
        said.push_str(&match held {
            Some(HeadAt::Branch(branch)) if branch == state.branch => {
                format!("Already on '{short}'\n")
            }
            _ => format!("Switched to branch '{short}'\n"),
        });
        crate::diagnostics::emit(said.as_bytes())?;
        match self.upstream_ref(short)? {
            Some(upstream) => self.say_beside(&upstream, tip, out),
            None => Ok(()),
        }
    }

    fn bisect_return(&self, state: &super::BisectState) -> Res<(RefTarget, ObjectId)> {
        if let Some(commit) = state.detached_at() {
            return Ok((RefTarget::Oid(commit), commit));
        }
        let tip = self
            .store
            .refs
            .resolve(&state.branch)?
            .ok_or("bisect reset: the branch is gone")?;
        Ok((RefTarget::Symbolic(state.branch.clone()), tip))
    }
}
