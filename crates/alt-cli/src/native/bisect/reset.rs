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
        let at = self.bisect_head()?;
        self.ensure_clean("bisect reset")?;
        let back = state.detached_at();
        let tip = match back {
            Some(commit) => commit,
            None => self
                .store
                .refs
                .resolve(&state.branch)?
                .ok_or("bisect reset: the branch is gone")?,
        };
        // where git has HEAD now: on the branch until a commit was tested
        let held = self.head_at()?;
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
                    new: Some(match back {
                        Some(commit) => RefTarget::Oid(commit),
                        None => RefTarget::Symbolic(state.branch.clone()),
                    }),
                },
                RefChange {
                    name: scratch,
                    old: Some(RefTarget::Oid(at)),
                    new: None,
                },
            ],
        )?;
        crate::durable::remove_file(self.bisect_state_path())?;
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
            Some(HeadAt::Branch(_)) => format!("Already on '{short}'\n"),
            _ => format!("Switched to branch '{short}'\n"),
        });
        crate::diagnostics::emit(said.as_bytes())?;
        match self.upstream_ref(short)? {
            Some(upstream) => self.say_beside(&upstream, tip, out),
            None => Ok(()),
        }
    }
}
