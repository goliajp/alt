//! `alt branch -d` and `-D`: branches deleted, a branch that is not
//! merged kept unless the deletion is forced, as by git.

use super::*;

impl NativeRepo<'_> {
    /// Deletes the branches `names`, remote-tracking ones with `remotes`,
    /// in one undoable op. Without `force` a branch is deleted only where
    /// its upstream, or HEAD where it has none, has its commit. Says in
    /// git's words what it deleted and what it did not, and fails with
    /// status 1 where it left any; a warning alone fails nothing.
    pub fn delete_branches(
        &mut self,
        names: &[String],
        remotes: bool,
        force: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let (prefix, kind) = match remotes {
            true => ("refs/remotes/", "remote-tracking branch"),
            false => ("refs/heads/", "branch"),
        };
        // git never refuses a remote-tracking branch for what it lacks
        let force = force || remotes;
        let head = match force {
            true => None,
            false => self.head_commit()?,
        };
        let (mut said, mut deleted) = (String::new(), Vec::<(String, String, RefTarget)>::new());
        let mut failed = false;
        for name in names {
            let full = format!("{prefix}{name}");
            if !remotes && let Some(held) = self.held_for_deletion(&full)? {
                said += &format!("error: cannot delete branch '{name}' {held}\n");
                failed = true;
                continue;
            }
            let Some(target) = self.store.refs.get(&full).cloned() else {
                let tracked = format!("refs/remotes/{name}");
                let tracked = !remotes && self.store.refs.get(&tracked).is_some();
                said += &match tracked {
                    true => {
                        format!("error: branch '{name}' not found.\nDid you forget --remote?\n")
                    }
                    false => format!("error: {kind} '{name}' not found\n"),
                };
                failed = true;
                continue;
            };
            if deleted.iter().any(|(other, ..)| *other == full) {
                continue;
            }
            if let (RefTarget::Oid(commit), false) = (&target, force)
                && !self.merged(name, *commit, head, &mut said)?
            {
                said += &self.not_fully_merged(name)?;
                failed = true;
                continue;
            }
            let was = match &target {
                RefTarget::Oid(commit) => self.store.odb.abbrev()?.of(commit)?,
                RefTarget::Symbolic(to) => to.clone(),
            };
            deleted.push((full, was, target));
        }
        if !deleted.is_empty() {
            let changes: Vec<RefChange> = deleted
                .iter()
                .map(|(full, _, target)| RefChange {
                    name: full.clone(),
                    old: Some(target.clone()),
                    new: None,
                })
                .collect();
            self.commit_refs_only("branch", &changes)?;
        }
        let shown = match remotes {
            true => "remote-tracking branch",
            false => "branch",
        };
        for (full, was, _) in &deleted {
            let name = &full[prefix.len()..];
            writeln!(out, "Deleted {shown} {name} (was {was}).")?;
            if !remotes {
                // what the branch followed goes with it, as with git
                crate::config_cmd::drop_section(&self.store.git_view()?, "branch", name)?;
            }
        }
        if failed {
            return Err(said::refused(&said, 1));
        }
        crate::diagnostics::emit(said.as_bytes())?;
        Ok(())
    }

    /// Where the branch `full` is checked out, rebased or bisected, in
    /// git's words, none where it is free to go.
    fn held_for_deletion(&self, full: &str) -> Res<Option<String>> {
        if let Some((at, "bisected")) = self.busy_at(full, true)? {
            return Ok(Some(format!(
                "used by worktree at '{}' for bisect",
                at.display()
            )));
        }
        let held = self.held_at(full, true)?;
        Ok(held.map(|at| format!("used by worktree at '{}'", at.display())))
    }

    /// The commit HEAD is at, none where its branch has no commit yet.
    fn head_commit(&self) -> Res<Option<ObjectId>> {
        Ok(self.store.refs.resolve(&self.head_ref)?)
    }

    /// Whether the commit `commit` of the branch `name` is in its
    /// upstream, or in `head` where the upstream is not there; git's
    /// warning goes into `said` where the two would not agree.
    fn merged(
        &self,
        name: &str,
        commit: ObjectId,
        head: Option<ObjectId>,
        said: &mut String,
    ) -> Res<bool> {
        let upstream = self.upstream_ref(name)?;
        let reference = upstream.as_deref().and_then(|full| {
            let at = self.store.refs.resolve(full).ok().flatten()?;
            Some((full, at))
        });
        let Some((full, at)) = reference else {
            return match head {
                Some(head) => self.is_ancestor(commit, head),
                None => Ok(false),
            };
        };
        let merged = self.is_ancestor(commit, at)?;
        let Some(head) = head.filter(|head| *head != at) else {
            return Ok(merged);
        };
        match (merged, self.is_ancestor(commit, head)?) {
            (true, false) => {
                *said += &format!(
                    "warning: deleting branch '{name}' that has been merged to\n         \
                     '{full}', but not yet merged to HEAD\n"
                )
            }
            (false, true) => {
                *said += &format!(
                    "warning: not deleting branch '{name}' that is not yet merged to\n         \
                     '{full}', even though it is merged to HEAD\n"
                )
            }
            _ => {}
        }
        Ok(merged)
    }

    /// The ref of the upstream `branch.<name>.remote` and
    /// `branch.<name>.merge` give the branch `name`, as git names it.
    pub(in crate::native) fn upstream_ref(&self, name: &str) -> Res<Option<String>> {
        let settings = self.settings()?;
        let said = |key: &str| settings.get_str("branch", Some(name.as_bytes()), key);
        let (Some(remote), Some(merge)) = (said("remote"), said("merge")) else {
            return Ok(None);
        };
        let (remote, merge) = (remote.to_string(), merge.to_string());
        if remote == "." {
            return Ok(Some(merge));
        }
        let short = merge.strip_prefix("refs/heads/").unwrap_or(&merge);
        Ok(Some(format!("refs/remotes/{remote}/{short}")))
    }

    /// git's refusal of a branch that is not merged, with its advice
    /// unless `advice.forceDeleteBranch` is off.
    fn not_fully_merged(&self, name: &str) -> Res<String> {
        let mut said = format!("error: the branch '{name}' is not fully merged\n");
        let advise = match self
            .settings()?
            .get_bool("advice", None, "forcedeletebranch")
        {
            Some(set) => set?,
            None => true,
        };
        if advise {
            said += &format!(
                "hint: If you are sure you want to delete it, run 'alt branch -D {name}'\n\
                 hint: Disable this message with \"alt config advice.forceDeleteBranch false\"\n"
            );
        }
        Ok(said)
    }
}
