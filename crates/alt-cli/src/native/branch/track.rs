//! What a branch made with `--track` or `--no-track` follows.

use super::*;

impl NativeRepo<'_> {
    /// What a branch made at `start`, HEAD where none is given, follows
    /// as `track` asks; refused in git's words where `--track` names a
    /// start that is no branch.
    pub(super) fn to_follow(&self, start: Option<&str>, track: Track) -> Res<Option<Followed>> {
        let start_or_head = start.unwrap_or("HEAD");
        match track {
            Track::Never => Ok(None),
            Track::Auto => match start {
                Some(start) => self.followed(start),
                None => Ok(None),
            },
            Track::Direct => {
                if let Some(remote) = self.followed(start_or_head)? {
                    return Ok(Some(remote));
                }
                match self.local_branch(start_or_head)? {
                    Some(branch) => Ok(Some(Followed {
                        remote: ".".to_owned(),
                        branch,
                    })),
                    None => Err(self.no_branch_to_track(start_or_head)?),
                }
            }
            Track::Inherit => {
                let Some(branch) = self.local_branch(start_or_head)? else {
                    return self.followed(start_or_head);
                };
                let settings = self.settings()?;
                let said = |key| settings.get_str("branch", Some(branch.as_bytes()), key);
                Ok(match (said("remote"), said("merge")) {
                    (Some(remote), Some(merge)) => Some(Followed {
                        remote: remote.to_string(),
                        branch: merge
                            .to_string()
                            .trim_start_matches("refs/heads/")
                            .to_owned(),
                    }),
                    _ => None,
                })
            }
        }
    }

    /// The local branch `start` names, by its short name: a branch, its
    /// full name, or `HEAD` on one.
    fn local_branch(&self, start: &str) -> Res<Option<String>> {
        let full = match start {
            "HEAD" | "@" => match self.store.refs.get(&self.head_ref) {
                Some(RefTarget::Symbolic(to)) => to.clone(),
                _ => return Ok(None),
            },
            _ if start.starts_with("refs/heads/") => start.to_owned(),
            _ => format!("refs/heads/{start}"),
        };
        Ok(full
            .strip_prefix("refs/heads/")
            .filter(|_| self.store.refs.get(&full).is_some())
            .map(str::to_owned))
    }

    /// git's refusal of `--track` from a start that is no branch: one
    /// that names nothing, with its advice, or one that is no branch.
    fn no_branch_to_track(&self, start: &str) -> Res<Box<dyn std::error::Error>> {
        if self.commit_named(start)?.is_some() || self.branch_point(start).is_ok() {
            return Ok(settings::fatal(format!(
                "cannot set up tracking information; starting point '{start}' is not a branch"
            )));
        }
        let mut said = format!("fatal: the requested upstream branch '{start}' does not exist\n");
        let advise = match self
            .settings()?
            .get_bool("advice", None, "setupstreamfailure")
        {
            Some(set) => set?,
            None => true,
        };
        if advise {
            said += "hint:
hint: If you are planning on basing your work on an upstream
hint: branch that already exists at the remote, you may need to
hint: run \"alt fetch\" to retrieve it.
hint:
hint: If you are planning to push out a new local branch that
hint: will track its remote counterpart, you may want to use
hint: \"alt push -u\" to set the upstream config as you push.
hint: Disable this message with \"alt config advice.setUpstreamFailure false\"
";
        }
        Ok(said::refused(&said, 128))
    }
}
