//! The commit a revert makes, and what the command says of it.

use super::super::commit::NewCommit;
use super::super::*;

impl NativeRepo<'_> {
    /// What a revert of `target` says that stopped in `conflicts`.
    pub(super) fn say_revert_stopped(
        &self,
        target: ObjectId,
        conflicts: &[BString],
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        if json {
            return self.report_merge(true, out, "conflicted", None, conflicts, "");
        }
        cherry_pick::say_conflicts(out, "Merge", conflicts)?;
        let short = &target.to_string()[..7];
        writeln!(
            out,
            "error: could not revert {short}; fix the conflicts, `alt add` them and run `alt \
             revert --continue` (or `alt revert --abort`)"
        )?;
        Ok(())
    }

    /// Records a revert commit on top of `head`, refusing one that changes
    /// nothing (git stops there too).
    pub(in crate::native) fn commit_revert(
        &mut self,
        head: ObjectId,
        tree: ObjectId,
        msg: &str,
    ) -> Res<ObjectId> {
        let head_tree = self.commit_tree(head)?;
        if head_tree == tree {
            return Err("revert: nothing to commit, the revert changes nothing".into());
        }
        let branch = self.head_branch()?;
        let (author, committer) = (self.author()?, self.committer()?);
        self.record_commit(
            NewCommit {
                effects: recovery::RefEffects::RefsOnly,
                tree,
                parents: &[head],
                author: &author.sig(),
                committer: &committer.sig(),
                message: msg.as_bytes(),
            },
            &branch,
            Some(head),
            "revert",
            &Default::default(),
        )
    }

    pub(in crate::native) fn report_revert(
        &self,
        commit: ObjectId,
        msg: &str,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let branch = self.head_branch()?;
        let short = branch.strip_prefix("refs/heads/").unwrap_or(&branch);
        if json {
            use crate::json::Json;
            crate::json::emit(
                out,
                vec![
                    ("branch", Json::str(short)),
                    ("commit", Json::str(commit.to_string())),
                ],
            )?;
        } else {
            let title = msg.lines().next().unwrap_or("");
            writeln!(out, "[{short} {}] {title}", &commit.to_string()[..7])?;
        }
        Ok(())
    }

    /// Says, as git's commit does where a revert of `target` leaves the
    /// tree as it is, how the tree stands.
    pub(in crate::native) fn say_nothing_reverted(
        &self,
        target: ObjectId,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        if json {
            use crate::json::Json;
            let fields = vec![
                ("result", Json::str("empty")),
                ("source", Json::str(target.to_string())),
            ];
            return Ok(crate::json::emit(out, fields)?);
        }
        self.status(None, (false, false), out)
    }
}
