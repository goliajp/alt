//! A branch beside the upstream it follows: the name git gives the
//! upstream and how far apart the two are.

use super::*;

/// The upstream of a branch, as `status -sb` and `branch -vv` show it.
pub(in crate::native) struct Tracked {
    /// the upstream, as short as names it alone
    pub(in crate::native) shown: String,
    /// `ahead N`, `behind M`, both, or `gone` where the upstream is not
    /// there; `None` where the two are at one commit
    pub(in crate::native) apart: Option<String>,
}

impl NativeRepo<'_> {
    /// The upstream of the branch `short` at `ours`, where it has one.
    pub(in crate::native) fn tracked(
        &self,
        short: &str,
        ours: Option<ObjectId>,
    ) -> Res<Option<Tracked>> {
        let Some(upstream) = self.upstream_ref(short)? else {
            return Ok(None);
        };
        let is_ref = |name: &str| Ok(self.store.refs.get(name).is_some());
        let shown = crate::symbolic_ref::shortened_by(&upstream, is_ref)?.to_owned();
        let theirs = self.store.refs.resolve(&upstream)?;
        let apart = match (ours, theirs) {
            (Some(ours), Some(theirs)) if ours == theirs => None,
            (Some(ours), Some(theirs)) => {
                let distance = self.ahead_behind(ours, theirs, usize::MAX)?;
                Some(match (distance.ahead, distance.behind) {
                    (ahead, 0) => format!("ahead {ahead}"),
                    (0, behind) => format!("behind {behind}"),
                    (ahead, behind) => format!("ahead {ahead}, behind {behind}"),
                })
            }
            // git's word where either end is not there to count from
            _ => Some("gone".to_owned()),
        };
        Ok(Some(Tracked { shown, apart }))
    }
}

impl NativeRepo<'_> {
    /// git's lines of how the branch `short` at `ours` stands beside its
    /// upstream, as the long status shows them, with the advice of what
    /// to do unless `advice.statusHints` is off; `None` where the branch
    /// follows nothing; with `status.aheadBehind` off, only whether the
    /// two are at one commit. `of_status` for `status`, which advises a
    /// pull of diverged branches, where `commit` does not.
    pub(in crate::native) fn tracking_said(
        &self,
        short: &str,
        ours: ObjectId,
        of_status: bool,
    ) -> Res<Option<String>> {
        let Some(upstream) = self.upstream_ref(short)? else {
            return Ok(None);
        };
        let settings = self.settings()?;
        let advised = settings
            .get_bool("advice", None, "statushints")
            .transpose()?
            != Some(false);
        let is_ref = |name: &str| Ok(self.store.refs.get(name).is_some());
        let shown = crate::symbolic_ref::shortened_by(&upstream, is_ref)?;
        let hint = |text: &str| match advised {
            true => format!("  (use \"{text}\n"),
            false => String::new(),
        };
        let Some(theirs) = self.store.refs.resolve(&upstream)? else {
            let gone = format!("Your branch is based on '{shown}', but the upstream is gone.\n");
            return Ok(Some(
                gone + &hint("git branch --unset-upstream\" to fixup)"),
            ));
        };
        if ours == theirs {
            return Ok(Some(format!("Your branch is up to date with '{shown}'.\n")));
        }
        let quick = settings
            .get_bool("status", None, "aheadbehind")
            .transpose()?
            == Some(false);
        if quick {
            let said = format!("Your branch and '{shown}' refer to different commits.\n");
            return Ok(Some(
                said + &hint("git status --ahead-behind\" for details)"),
            ));
        }
        let distance = self.ahead_behind(ours, theirs, usize::MAX)?;
        let commits = |n: usize| if n == 1 { "commit" } else { "commits" };
        Ok(Some(match (distance.ahead, distance.behind) {
            (ahead, 0) => {
                format!(
                    "Your branch is ahead of '{shown}' by {ahead} {}.\n",
                    commits(ahead)
                ) + &hint("git push\" to publish your local commits)")
            }
            (0, behind) => {
                format!(
                    "Your branch is behind '{shown}' by {behind} {}, and can be fast-forwarded.\n",
                    commits(behind)
                ) + &hint("git pull\" to update your local branch)")
            }
            (ahead, behind) => {
                let said = format!(
                    "Your branch and '{shown}' have diverged,\n\
                     and have {ahead} and {behind} different {} each, respectively.\n",
                    commits(ahead + behind)
                );
                match of_status {
                    true => {
                        said + &hint(
                            "git pull\" if you want to integrate the remote branch with yours)",
                        )
                    }
                    false => said,
                }
            }
        }))
    }
}
