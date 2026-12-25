//! `branch --set-upstream-to` and `--unset-upstream`: what a branch that
//! is there follows, set or taken away.

use super::*;

impl NativeRepo<'_> {
    /// The branch `names` asks for by its short name, the current one
    /// where it names none or `HEAD`; `None` where that is asked and HEAD
    /// is on no branch. git's words `too_many` where it names more.
    fn branch_asked(&self, names: &[String], too_many: &str) -> Res<Option<String>> {
        match names {
            [] => self.current_short(),
            [one] if one == "HEAD" => self.current_short(),
            [one] if one.starts_with("@{-") => {
                let back = one[3..]
                    .strip_suffix('}')
                    .and_then(|n| n.parse::<usize>().ok());
                let before = match back.filter(|n| *n > 0) {
                    Some(n) => self
                        .store
                        .git_view()?
                        .branch_before(&self.head_ref, n - 1)?,
                    None => None,
                };
                Ok(Some(before.unwrap_or_else(|| one.clone())))
            }
            [one] => Ok(Some(one.clone())),
            _ => Err(settings::fatal(too_many.to_owned())),
        }
    }

    /// The branch HEAD is on, by its short name.
    fn current_short(&self) -> Res<Option<String>> {
        Ok(match self.store.refs.get(&self.head_ref) {
            Some(RefTarget::Symbolic(to)) => to.strip_prefix("refs/heads/").map(str::to_owned),
            _ => None,
        })
    }

    /// `branch -u <upstream> [<branch>]`: the branch named, the current
    /// one where none is, follows `upstream`, refused in git's words
    /// where the branch is none or not there yet, or `upstream` is no
    /// branch to follow.
    pub fn set_upstream(
        &mut self,
        upstream: &str,
        names: &[String],
        out: &mut impl Write,
    ) -> Res<()> {
        let Some(branch) = self.branch_asked(names, "too many arguments to set new upstream")?
        else {
            return Err(settings::fatal(format!(
                "could not set upstream of HEAD to {upstream} when it does not point to any branch"
            )));
        };
        let full = format!("refs/heads/{branch}");
        if self.store.refs.get(&full).is_none() {
            if names.is_empty() || self.held_at(&full, true)?.is_some() {
                return Err(settings::fatal(format!(
                    "no commit on branch '{branch}' yet"
                )));
            }
            self.ensure_not_a_remote(upstream, &branch)?;
            return Err(settings::fatal(format!("branch '{branch}' does not exist")));
        }
        let Some(followed) = self.to_follow(Some(upstream), Track::Direct)? else {
            return Ok(());
        };
        if followed.remote == "." && followed.branch == branch {
            let said = format!("warning: not setting branch '{branch}' as its own upstream\n");
            return Ok(crate::diagnostics::emit(said.as_bytes())?);
        }
        writeln!(out, "{}", self.follow(&branch, &followed)?)?;
        Ok(())
    }

    /// git's refusal of `branch -u <remote> <branch>` where the branch is
    /// not here but the remote has one of its name: a remote was given
    /// for the upstream, which takes `<remote>/<branch>`. Nothing where
    /// that is not so or `advice.setUpstreamFailure` is off.
    fn ensure_not_a_remote(&self, upstream: &str, branch: &str) -> Res<()> {
        let remotes = self.read_remotes()?;
        let remote = !upstream.contains('/') && remotes.iter().any(|r| r.name == upstream);
        let tracked = format!("refs/remotes/{upstream}/{branch}");
        if !remote || self.store.refs.get(&tracked).is_none() {
            return Ok(());
        }
        let settings = self.settings()?;
        let advise = match settings.get_bool("advice", None, "setupstreamfailure") {
            Some(set) => set?,
            None => true,
        };
        if !advise {
            return Ok(());
        }
        let said = format!(
            "fatal: --set-upstream-to takes a single <remote>/<branch> argument\n\
             hint: Did you mean to use: alt branch --set-upstream-to={upstream}/{branch}?\n\
             hint: Disable this message with \"alt config advice.setUpstreamFailure false\"\n"
        );
        Err(said::refused(&said, 128))
    }

    /// `branch --unset-upstream [<branch>]`: the branch named, the
    /// current one where none is, follows nothing; refused in git's
    /// words where it follows nothing already.
    pub fn unset_upstream(&mut self, names: &[String]) -> Res<()> {
        let Some(branch) = self.branch_asked(names, "too many arguments to unset upstream")? else {
            return Err(settings::fatal(
                "could not unset upstream of HEAD when it does not point to any branch".to_owned(),
            ));
        };
        let settings = self.settings()?;
        if settings
            .get_str("branch", Some(branch.as_bytes()), "merge")
            .is_none()
        {
            return Err(settings::fatal(format!(
                "branch '{branch}' has no upstream information"
            )));
        }
        let repo = self.store.git_view()?;
        for key in ["remote", "merge"] {
            crate::config_cmd::unset_everywhere(&repo, "branch", &branch, key)?;
        }
        Ok(())
    }
}
