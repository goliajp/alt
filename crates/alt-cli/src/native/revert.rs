//! `alt revert`: commits that undo earlier commits, as git makes them. A
//! sequence stops at the first conflict; its state lives next to the
//! workspace's index until `--continue` or `--abort`.

use std::collections::HashSet;

use super::*;

mod made;
mod resume;
mod state;
pub(super) use state::RevertState;

/// What a sequence remembers that waits `from` that one of `todo` on.
fn waits_from(todo: &[ObjectId], from: usize, (mainline, orig): Begun) -> RevertState {
    RevertState {
        current: None,
        todo: todo[from..].to_vec(),
        mainline,
        orig,
    }
}

/// The parent a sequence reverts merges to, and where its branch was.
type Begun = (Option<usize>, ObjectId);

enum Reverted {
    /// the commit made, and what git says of how its paths were merged
    Committed(ObjectId, Vec<u8>),
    Conflicted(merge::Said),
    /// it would write over a change that is not staged, or over a file
    /// nothing tracks
    Refused(Box<dyn std::error::Error>),
    /// it leaves the tree as it is, which is said after how its paths
    /// were merged
    Empty(Vec<u8>),
}

impl NativeRepo<'_> {
    /// `alt revert <rev>...`: one new commit per revision, each undoing it.
    /// Returns whether it stopped on a conflict.
    pub fn revert(
        &mut self,
        revs: &[String],
        mainline: Option<usize>,
        json: bool,
        out: &mut impl Write,
    ) -> Res<bool> {
        self.ensure_topic_branch_or_unborn("revert")?;
        self.ensure_no_merge_in_progress("revert")?;
        self.ensure_clean("revert")?;
        self.ensure_signing()?;
        let repo = self.store.git_view()?;
        let todo = revs
            .iter()
            .map(|r| {
                repo.rev_parse(&pathspec::at_head(&self.head_ref, r))?
                    .ok_or_else(|| format!("bad revision '{r}'").into())
            })
            .collect::<Res<Vec<ObjectId>>>()?;
        self.ensure_reverts_allowed(&todo, mainline)?;
        let orig = self.branch_tip("revert")?;
        self.run_reverts(todo, mainline, orig, &HashSet::new(), json, out)
    }

    pub(super) fn run_reverts(
        &mut self,
        todo: Vec<ObjectId>,
        mainline: Option<usize>,
        orig: ObjectId,
        dirty: &HashSet<BString>,
        json: bool,
        out: &mut impl Write,
    ) -> Res<bool> {
        for (i, &target) in todo.iter().enumerate() {
            // what waits once this one is committed, or stopped at
            let waits = |from: usize| waits_from(&todo, from, (mainline, orig));
            let reverted = self.revert_one(target, waits(i + 1), dirty);
            match reverted.map_err(|refused| self.still_reverting(refused))? {
                Reverted::Committed(commit, said) => {
                    merge::say(&said, json, out)?;
                    self.report_revert(commit, true, json, out)?;
                }
                Reverted::Conflicted(said) => {
                    self.say_revert_stopped(target, &said, json, out)?;
                    return Ok(true);
                }
                Reverted::Empty(said) => {
                    merge::say(&said, json, out)?;
                    // git's commit finds nothing and says how the tree
                    // stands; what else was to be reverted waits behind it
                    match i + 1 < todo.len() {
                        true => self.save_revert_refused(&waits(i))?,
                        false => self.clear_revert_state()?,
                    }
                    self.settle_state()?;
                    self.say_nothing_reverted(target, json, out)?;
                    return Ok(true);
                }
                Reverted::Refused(why) => {
                    // git forgets the revert it refused; it waits here. The
                    // only one asked for begins no sequence, as for git
                    if todo.len() > 1 || self.revert_state()?.is_some() {
                        self.save_revert_refused(&waits(i))?;
                        self.settle_state()?;
                    }
                    return Err(self.still_reverting(why));
                }
            }
        }
        self.clear_revert_state()?;
        self.settle_state()?;
        Ok(false)
    }

    /// The refusal of one revert as it is told where others wait behind
    /// it, or were made before it: the sequence is still there.
    fn still_reverting(&self, refused: Box<dyn std::error::Error>) -> Box<dyn std::error::Error> {
        let still = "the revert is still in progress, and this commit is yet to be reverted: \
                     `alt revert --continue` goes on once what is named is out of the way, `alt \
                     revert --skip` passes it over, and `alt revert --abort` gives the reverts up";
        match self.revert_state() {
            Ok(Some(_)) => said::hinted(refused, still),
            _ => refused,
        }
    }

    /// Reverts one commit onto the branch tip: a three-way merge whose base is
    /// the commit and whose other side is its (mainline) parent. `rest` is
    /// what the sequence remembers after it, which holds with its commit;
    /// where it stops, that it stopped at this one holds with the conflict.
    /// Refused where it would write one of the files `dirty`.
    fn revert_one(
        &mut self,
        target: ObjectId,
        rest: RevertState,
        dirty: &HashSet<BString>,
    ) -> Res<Reverted> {
        let mainline = rest.mainline;
        let head = self.branch_tip("revert")?;
        let parent = self.revert_parent(target, mainline)?;
        let base = self.commit_entries(target)?;
        let ours = self.commit_entries(head)?;
        let theirs = match parent {
            Some(p) => self.commit_entries(p)?,
            None => Vec::new(), // reverting a root commit removes what it added
        };
        let subject = self.subject_of(target)?;
        let label = format!("parent of {} ({subject})", &target.to_string()[..7]);
        let resolved = self.merge_trees(&base, &ours, &theirs, &label)?;
        if let Err(why) = self.revert_free(&ours, &resolved, dirty) {
            return Ok(Reverted::Refused(why));
        }
        self.store.odb.flush()?;
        let said = merge::Said::of(&resolved);
        if !said.conflicts.is_empty() {
            let current = Some(target);
            self.save_revert_state(&RevertState { current, ..rest })?;
            self.write_conflicted(&resolved)?;
            return Ok(Reverted::Conflicted(said));
        }
        let said = said.text;
        let entries: Vec<WorkEntry> = resolved.into_iter().filter_map(|r| r.entry).collect();
        let tree = self.store_tree(&entries)?;
        if self.commit_tree(head)? == tree {
            return Ok(Reverted::Empty(said));
        }
        let old = index_entries(&self.index()?);
        let intent = match self.looked_revert(&old, &entries)? {
            Ok(intent) => intent,
            Err(why) => return Ok(Reverted::Refused(why)),
        };
        let msg = self.revert_message(target, mainline)?;
        self.save_revert_rest(&rest)?;
        self.checkout_intent = Some(intent);
        let result = self.commit_revert(head, tree, &msg, "revert");
        self.checkout_intent = None;
        Ok(Reverted::Committed(result?, said))
    }

    /// The checkout a revert makes with its commit, looked at before
    /// the commit is made: whatever refuses the files refuses before it,
    /// and the revert so refused waits as any that is refused.
    fn looked_revert(
        &mut self,
        old: &[WorkEntry],
        entries: &[WorkEntry],
    ) -> Res<Result<checkout_recovery::CheckoutIntent, Box<dyn std::error::Error>>> {
        match self.looked_checkout(old, entries) {
            Err(why) if said::changed_nothing(why.as_ref()) => Ok(Err(why)),
            looked => looked.map(Ok),
        }
    }

    /// Refuses the revert that resolved to `resolved` over `ours` where it
    /// would write over one of the files `dirty`, or over a file nothing
    /// tracks.
    fn revert_free(
        &self,
        ours: &[WorkEntry],
        resolved: &[merge::Resolved],
        dirty: &HashSet<BString>,
    ) -> Res<()> {
        resume::ensure_none_overwritten(ours, resolved, dirty, "revert")?;
        self.ensure_resolved_free(ours, resolved, "fatal: revert failed\n", 128)
    }

    /// The parent a revert of `target` goes back to: its only parent, or for
    /// a merge the one `-m` names. Git's rules for when `-m` is required or
    /// refused apply.
    pub(super) fn revert_parent(
        &self,
        target: ObjectId,
        mainline: Option<usize>,
    ) -> Res<Option<ObjectId>> {
        let short = &target.to_string()[..7];
        let parents = self.commit_parents(target)?;
        match (parents.len(), mainline) {
            (0, None) => Ok(None),
            (1, None) => Ok(Some(parents[0])),
            (n, None) => Err(format!(
                "revert: commit {short} is a merge ({n} parents) but no -m option was given"
            )
            .into()),
            (n, Some(_)) if n < 2 => Err(format!(
                "revert: mainline was specified but commit {short} is not a merge"
            )
            .into()),
            (n, Some(m)) => parents
                .get(m.wrapping_sub(1))
                .copied()
                .map(Some)
                .ok_or_else(|| {
                    format!("revert: commit {short} does not have parent {m} (it has {n})").into()
                }),
        }
    }

    /// Git's revert message: `Revert "<subject>"` (or `Reapply "…"` when the
    /// subject is itself a revert) and a line naming the reverted commit.
    pub(super) fn revert_message(&self, target: ObjectId, mainline: Option<usize>) -> Res<String> {
        let obj = self
            .store
            .odb
            .get(&target)?
            .ok_or("commit missing from store")?;
        let commit = alt_git_codec::Commit::parse(&obj.data)?;
        let message = String::from_utf8_lossy(commit.message()).into_owned();
        let subject = message.lines().next().unwrap_or("");
        let title = match subject
            .strip_prefix("Revert \"")
            .and_then(|s| s.strip_suffix('"'))
        {
            Some(inner) => format!("Reapply \"{inner}\""),
            None => format!("Revert \"{subject}\""),
        };
        let body = match mainline {
            Some(_) => {
                let parent = self
                    .revert_parent(target, mainline)?
                    .ok_or("merge without parents")?;
                format!("This reverts commit {target}, reversing\nchanges made to {parent}.")
            }
            None => format!("This reverts commit {target}."),
        };
        Ok(format!("{title}\n\n{body}\n"))
    }

    pub(super) fn branch_tip(&self, verb: &str) -> Res<ObjectId> {
        let branch = self.head_branch()?;
        Ok(self
            .store
            .refs
            .resolve(&branch)?
            .ok_or_else(|| format!("{verb}: the branch has no commits yet"))?)
    }

    pub(super) fn commit_tree(&self, commit: ObjectId) -> Res<ObjectId> {
        let obj = self
            .store
            .odb
            .get(&commit)?
            .ok_or("commit missing from store")?;
        Ok(alt_git_codec::Commit::parse(&obj.data)?
            .tree()
            .ok_or("commit without a tree")?)
    }

    pub(super) fn commit_parents(&self, commit: ObjectId) -> Res<Vec<ObjectId>> {
        let obj = self
            .store
            .odb
            .get(&commit)?
            .ok_or("commit missing from store")?;
        Ok(alt_git_codec::Commit::parse(&obj.data)?.parents().collect())
    }
}
