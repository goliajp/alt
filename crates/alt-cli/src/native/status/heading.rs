//! What the long status says before its paths: where HEAD stands, and
//! the rebase or the bisect under way, as git says them.

use super::*;

impl NativeRepo<'_> {
    /// The head of the long status: the branch HEAD is on, with how it
    /// stands beside its upstream, or where HEAD is on no branch; then
    /// the bisect under way.
    pub(super) fn say_head(
        &self,
        detached: Option<ObjectId>,
        (branch, view): (&str, View),
        out: &mut impl Write,
    ) -> Res<()> {
        match detached {
            None => {
                let short = branch.strip_prefix("refs/heads/").unwrap_or(branch);
                writeln!(out, "On branch {short}")?;
                if let Some(ours) = self.store.refs.resolve(branch)?
                    && let Some(said) = self.tracking_said(short, ours, view == View::Long)?
                {
                    writeln!(out, "{said}")?;
                }
            }
            Some(head) => self.say_off_branch(head, out)?,
        }
        self.say_bisecting(out)
    }

    /// Where HEAD at `head` is on no branch: the rebase that has it
    /// there, or where it was detached at or from.
    fn say_off_branch(&self, head: ObjectId, out: &mut impl Write) -> Res<()> {
        if let Some(rebase) = self.rebase_state()? {
            let onto = self.store.odb.abbrev()?.of(&rebase.onto)?;
            writeln!(out, "interactive rebase in progress; onto {onto}")?;
            return Ok(());
        }
        match self.detached_from(head)? {
            Some((from, true)) => writeln!(out, "HEAD detached at {from}")?,
            Some((from, false)) => writeln!(out, "HEAD detached from {from}")?,
            None => writeln!(out, "Not currently on any branch.")?,
        }
        Ok(())
    }

    /// The bisect under way and where it started, with how to leave it
    /// unless `advice.statusHints` is off.
    fn say_bisecting(&self, out: &mut impl Write) -> Res<()> {
        let Some(state) = self.bisect_state()? else {
            return Ok(());
        };
        let from = self.bisect_started_on(&state)?;
        writeln!(
            out,
            "You are currently bisecting, started from branch '{from}'."
        )?;
        let hints = self.settings()?.get_bool("advice", None, "statushints");
        if hints.transpose()? != Some(false) {
            writeln!(
                out,
                "  (use \"git bisect reset\" to get back to the original branch)"
            )?;
        }
        Ok(writeln!(out)?)
    }
}
