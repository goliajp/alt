//! What the long status says before its paths: where HEAD stands, and
//! the rebase or the bisect under way, as git says them.

use super::super::rebase::RebaseState;
use super::super::sequence_editor::Step;
use super::*;

impl NativeRepo<'_> {
    /// The head of the long status: the branch HEAD is on, with how it
    /// stands beside its upstream, or where HEAD is on no branch; then
    /// the rebase under way, with paths still `unmerged` or none, and
    /// the bisect.
    pub(super) fn say_head(
        &self,
        detached: Option<ObjectId>,
        (branch, view, unmerged): (&str, View, bool),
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
        if let Some(rebase) = self.rebase_state()? {
            self.say_rebasing(&rebase, unmerged, out)?;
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

    /// Whether git's hints are shown: unless `advice.statusHints` is off.
    pub(super) fn status_hints(&self) -> Res<bool> {
        let hints = self.settings()?.get_bool("advice", None, "statushints");
        Ok(hints.transpose()? != Some(false))
    }

    /// The bisect under way and where it started, with how to leave it
    /// where hints are shown.
    fn say_bisecting(&self, out: &mut impl Write) -> Res<()> {
        let Some(state) = self.bisect_state()? else {
            return Ok(());
        };
        let from = self.bisect_started_on(&state)?;
        let line = format!("You are currently bisecting, started from branch '{from}'.");
        let advice = ["use \"git bisect reset\" to get back to the original branch"];
        said(out, &line, self.status_hints()?, &advice)?;
        Ok(writeln!(out)?)
    }

    /// The rebase under way: the steps it did and has still to do, the
    /// last two of the one and the first two of the other, then where it
    /// stands, with how to go on where hints are shown.
    fn say_rebasing(&self, rebase: &RebaseState, unmerged: bool, out: &mut impl Write) -> Res<()> {
        let hints = self.status_hints()?;
        let (done, todo) = (&rebase.done, &rebase.todo);
        match done.len() {
            0 => writeln!(out, "No commands done.")?,
            n => {
                let head = counted(n, "Last command done", "Last commands done");
                writeln!(
                    out,
                    "{head} ({n} {}):",
                    counted(n, "command done", "commands done")
                )?;
                for step in &done[n.saturating_sub(2)..] {
                    writeln!(out, "   {}", self.step_line(step)?)?;
                }
                if n > 2 && hints {
                    writeln!(out, "  (see more in file .git/rebase-merge/done)")?;
                }
            }
        }
        match todo.len() {
            0 => writeln!(out, "No commands remaining.")?,
            n => {
                let head = counted(n, "Next command to do", "Next commands to do");
                let left = counted(n, "remaining command", "remaining commands");
                writeln!(out, "{head} ({n} {left}):")?;
                for step in todo.iter().take(2) {
                    writeln!(out, "   {}", self.step_line(step)?)?;
                }
                if hints {
                    writeln!(out, "  (use \"git rebase --edit-todo\" to view and edit)")?;
                }
            }
        }
        let onto = self.store.odb.abbrev()?.of(&rebase.onto)?;
        let branch = &rebase.branch;
        let short = branch.strip_prefix("refs/heads/").unwrap_or(branch);
        let (rebasing, editing) = match rebase.detached {
            Some(_) => (
                "You are currently rebasing.".to_owned(),
                "You are currently editing a commit during a rebase.".to_owned(),
            ),
            None => (
                format!("You are currently rebasing branch '{short}' on '{onto}'."),
                format!(
                    "You are currently editing a commit while rebasing branch '{short}' on '{onto}'."
                ),
            ),
        };
        if unmerged {
            let advice = [
                "fix conflicts and then run \"git rebase --continue\"",
                "use \"git rebase --skip\" to skip this patch",
                "use \"git rebase --abort\" to check out the original branch",
            ];
            said(out, &rebasing, hints, &advice)?;
        } else if rebase.stopped() {
            // git says so while the message of the step it stopped on waits
            let advice = ["all conflicts fixed: run \"git rebase --continue\""];
            said(out, &rebasing, hints, &advice)?;
        } else {
            let advice = [
                "use \"git commit --amend\" to amend the current commit",
                "use \"git rebase --continue\" once you are satisfied with your changes",
            ];
            said(out, &editing, hints, &advice)?;
        }
        Ok(writeln!(out)?)
    }

    /// `step` as git's list of the steps of a rebase has it.
    fn step_line(&self, step: &Step) -> Res<String> {
        let abbrev = self.store.odb.abbrev()?;
        Ok(match step {
            Step::Replay(action, commit) => {
                let subject = self.subject_of(*commit)?;
                format!("{} {} # {subject}", action.word(), abbrev.of(commit)?)
            }
            Step::Run(command) => format!("exec {command}"),
            Step::Label(name) => format!("label {name}"),
            Step::Reset(to) => format!("reset {to}"),
            Step::Merge(commit, brought) => {
                let subject = self.subject_of(*commit)?;
                let brought = brought.join(" ");
                format!("merge -C {} {brought} # {subject}", abbrev.of(commit)?)
            }
        })
    }
}

/// `line`, with the `advice` under it where `hints`.
fn said(out: &mut impl Write, line: &str, hints: bool, advice: &[&str]) -> Res<()> {
    writeln!(out, "{line}")?;
    for advice in advice.iter().filter(|_| hints) {
        writeln!(out, "  ({advice})")?;
    }
    Ok(())
}

/// `one` for one of something, `many` for any other number.
fn counted<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    match n {
        1 => one,
        _ => many,
    }
}
