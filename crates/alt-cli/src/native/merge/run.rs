//! `alt merge`: working out how two commits merge, and bringing the
//! result onto the current branch.

use super::*;

impl NativeRepo<'_> {
    /// `alt merge <commit>`: three-way merge what `branch_name` names, a
    /// branch or any other commit, into the current branch.
    /// Returns whether the merge stopped in conflict. Fast-forwards when our
    /// branch is strictly behind and `ff` lets it; otherwise writes a
    /// two-parent merge commit (clean) or leaves conflict markers + unmerged
    /// index entries and makes no commit (conflicting). What is not
    /// committed stays where the merge writes nothing, and refuses it
    /// where it would write, as for git. A merge commit carries `message`
    /// where there is one.
    pub fn merge(
        &mut self,
        (branch_name, message): (&str, Option<&str>),
        ff: FastForward,
        told: Told,
        out: &mut impl Write,
    ) -> Res<bool> {
        let json = told.json;
        self.ensure_topic_branch_or_unborn("merge")?;
        self.ensure_merge_concluded()?;
        let mut brought = self.brought(branch_name)?;
        brought.said = message.map(str::to_owned);
        let cur = self.head_branch()?;
        let ours = self
            .store
            .refs
            .resolve(&cur)?
            .ok_or("cannot merge into an unborn branch")?;
        // a detached HEAD is merged into as `HEAD`, in any workspace
        let into = cur.strip_prefix("refs/heads/").unwrap_or("HEAD").to_owned();
        let plan = self.plan_merge(ours, &brought, ff)?;
        if let Plan::FastForward(theirs) = plan {
            self.say_updating(told, (ours, theirs), out)?;
        }
        let old = index_entries(&self.index()?);
        let Some(landing) = self.landing(&plan, ours, &old)? else {
            if !told.quiet || json {
                self.report_merge(json, out, "up_to_date", None, &[], "Already up to date.")?;
            }
            return Ok(false);
        };
        match self.conclude_merge(plan, ours, &brought, &into)? {
            MergeOutcome::UpToDate => unreachable!("answered above"),
            MergeOutcome::FastForward(commit) => {
                self.land_merge(branch_name, (&cur, ours, commit), (&old, &landing))?;
                let said = match message {
                    Some(_) => "Fast-forward (no commit created; -m option ignored)",
                    None => "Fast-forward",
                };
                self.say_landed(told, ("fast_forward", said), (ours, commit), out)?;
            }
            MergeOutcome::Merged {
                commit,
                entries,
                said,
            } => {
                self.land_merge(branch_name, (&cur, ours, commit), (&old, &entries))?;
                self.say_merged(told, &said, (ours, commit), out)?;
            }
            MergeOutcome::Conflicted(resolved) => {
                let theirs = brought.commit;
                self.keep_merge_message(theirs, &self.merge_message(&brought, ours, &into)?)?;
                self.start_merge(theirs)?;
                let written = self.write_conflicted(&resolved);
                written.map_err(|refused| self.not_begun(refused))?;
                self.say_stopped(&resolved, json, out)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Moves `cur` from `ours` to `commit` and the files from `old` to
    /// `new`, logged by the name `asked` the merge was asked with.
    fn land_merge(
        &mut self,
        asked: &str,
        (cur, ours, commit): (&str, ObjectId, ObjectId),
        (old, new): (&[WorkEntry], &[WorkEntry]),
    ) -> Res<()> {
        let to = head::HeadTo::Moved(asked.to_owned());
        self.heading_to(to, |repo| {
            repo.advance_branch_checkout("merge", cur, ours, commit, old, new)
        })
    }

    /// The index a fast-forward of `plan` leaves, with what is staged
    /// kept; nothing of that for a merge that makes a commit or stops,
    /// and `None` where there is nothing to merge. Refused where what is
    /// not committed would be written over.
    fn landing(
        &self,
        plan: &Plan,
        ours: ObjectId,
        old: &[WorkEntry],
    ) -> Res<Option<Vec<WorkEntry>>> {
        Ok(Some(match plan {
            Plan::UpToDate => return Ok(None),
            Plan::FastForward(commit) => {
                let (head, target) = (self.commit_entries(ours)?, self.commit_entries(*commit)?);
                self.carry(&head, &target, old, &switch::MERGE)?.0
            }
            Plan::Theirs(entries) => {
                self.ensure_merge_keeps(local::written(old, entries), None)?;
                Vec::new()
            }
            Plan::Resolved(resolved) => {
                self.ensure_merge_keeps(local::resolved(old, resolved), None)?;
                Vec::new()
            }
        }))
    }

    /// What merging `brought` into `ours` comes to, before any commit is
    /// stored for it.
    pub(super) fn plan_merge(
        &mut self,
        ours: ObjectId,
        brought: &Brought,
        ff: FastForward,
    ) -> Res<Plan> {
        let plan = self.plan_over(ours, &[brought.commit], None, &brought.label, ff)?;
        // the files it merged are stored before anything names them
        if matches!(plan, Plan::Resolved(_)) {
            self.store.odb.flush()?;
        }
        Ok(plan)
    }

    /// [`plan_merge`](Self::plan_merge) of a commit that need not be
    /// stored yet: it has the commits `tips` behind it, and the tree
    /// `entries` where it is not `tips[0]` itself. `label` names it in a
    /// conflict. The files it merged are in the batch of objects under
    /// way, which the caller ends or takes back.
    pub(super) fn plan_over(
        &mut self,
        ours: ObjectId,
        tips: &[ObjectId],
        entries: Option<&[WorkEntry]>,
        label: &str,
        ff: FastForward,
    ) -> Res<Plan> {
        let theirs = tips[0];
        let bases = self.merge_bases(&[ours], tips)?;
        if entries.is_none() && bases == [theirs] {
            return Ok(Plan::UpToDate);
        }
        let brought = |repo: &Self| match entries {
            Some(entries) => Ok(entries.to_vec()),
            None => repo.commit_entries(theirs),
        };
        if bases == [ours] {
            if ff != FastForward::Never {
                return Ok(Plan::FastForward(theirs));
            }
            self.ensure_signing()?;
            // the tree of a merge that could have been a fast-forward is theirs
            return Ok(Plan::Theirs(brought(self)?));
        }
        if ff == FastForward::Only {
            return Err(settings::fatal(
                "Not possible to fast-forward, aborting.".into(),
            ));
        }
        // nobody to make the commit is found before anything is stored
        self.ensure_signing()?;
        let base_entries = self.base_entries(&bases)?;
        let ours_entries = self.commit_entries(ours)?;
        let theirs_entries = brought(self)?;
        let resolved = self.merge_trees(&base_entries, &ours_entries, &theirs_entries, label)?;
        Ok(Plan::Resolved(resolved))
    }

    /// The outcome of `plan`, with the merge commit stored where it makes
    /// one.
    pub(in crate::native) fn conclude_merge(
        &mut self,
        plan: Plan,
        ours: ObjectId,
        brought: &Brought,
        into: &str,
    ) -> Res<MergeOutcome> {
        let (entries, said) = match plan {
            Plan::UpToDate => return Ok(MergeOutcome::UpToDate),
            Plan::FastForward(theirs) => return Ok(MergeOutcome::FastForward(theirs)),
            Plan::Theirs(entries) => (entries, Vec::new()),
            Plan::Resolved(resolved) if resolved.iter().any(|r| r.conflicted) => {
                return Ok(MergeOutcome::Conflicted(resolved));
            }
            Plan::Resolved(resolved) => {
                let said = Said::of(&resolved).text;
                (resolved.into_iter().filter_map(|r| r.entry).collect(), said)
            }
        };
        let message = self.merge_message(brought, ours, into)?;
        let commit = self.write_merge_commit(ours, brought.commit, &entries, &message)?;
        Ok(MergeOutcome::Merged {
            commit,
            entries,
            said,
        })
    }

    /// Stores the commit that merges `theirs` into `ours` with the tree of
    /// `entries` and the message `msg`.
    fn write_merge_commit(
        &mut self,
        ours: ObjectId,
        theirs: ObjectId,
        entries: &[WorkEntry],
        msg: &str,
    ) -> Res<ObjectId> {
        let (author, committer) = (self.author()?, self.committer()?);
        let algo = self.store.algo()?;
        let tree = write_tree(&mut self.store.odb, entries, algo)?;
        let by = (&author.sig(), &committer.sig());
        let commit = self.write_encoded((tree, &[ours, theirs]), by, msg.as_bytes())?;
        self.store.odb.flush()?;
        Ok(commit)
    }
}

/// Whether a merge may end as a fast-forward, as git's `--ff`, `--no-ff`
/// and `--ff-only` say.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FastForward {
    /// fast-forward where the branch is behind, else a merge commit
    Allowed,
    /// a merge commit even where the branch is behind
    Never,
    /// a fast-forward, or nothing
    Only,
}

/// What a merge comes to, with nothing stored for it but the blobs of
/// the files it merged.
pub(in crate::native) enum Plan {
    /// `theirs` is already an ancestor of `ours`
    UpToDate,
    /// `ours` is an ancestor of `theirs`, which the branch advances to
    FastForward(ObjectId),
    /// `ours` is an ancestor of `theirs` and a merge commit is asked for:
    /// its tree is theirs
    Theirs(Vec<WorkEntry>),
    /// a three-way merge, path by path
    Resolved(Vec<Resolved>),
}

/// How a merge resolves once computed (no refs or work tree touched yet).
pub(in crate::native) enum MergeOutcome {
    /// `theirs` is already an ancestor of `ours`; nothing to do.
    UpToDate,
    /// `ours` is an ancestor of `theirs`; advance to this commit.
    FastForward(ObjectId),
    /// A clean three-way merge: this merge commit and its flattened tree,
    /// and what git says of how its paths were merged.
    Merged {
        commit: ObjectId,
        entries: Vec<WorkEntry>,
        said: Vec<u8>,
    },
    /// At least one path conflicts; the per-path resolutions to write out.
    Conflicted(Vec<Resolved>),
}
