//! `alt branch`: a branch made; and what a new branch follows where it
//! starts at a branch of a remote.

use super::*;

mod deleted;
mod head;
mod listed;
mod moved;
mod track;
mod tracked;
mod upstream;
pub(in crate::native) use tracked::Counted;
mod verbose;

/// The branch of a remote that a local branch follows.
pub(super) struct Followed {
    pub(super) remote: String,
    /// the branch as the remote has it, without `refs/heads/`
    pub(super) branch: String,
}

/// What a new branch follows, as `--track` and `--no-track` ask.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Track {
    /// the branch of a remote it starts at, as git's `branch.autoSetupMerge`
    Auto,
    Never,
    /// the branch it starts at, of a remote or not
    Direct,
    /// what the branch it starts at follows
    Inherit,
}

impl NativeRepo<'_> {
    /// `alt branch <name> [<start>]`: a new branch at `start`, HEAD where
    /// none is given, following what `track` asks.
    pub fn create_branch(
        &mut self,
        name: &str,
        start: Option<&str>,
        track: Track,
        out: &mut impl Write,
    ) -> Res<()> {
        check_branch_name(name)?;
        let full = format!("refs/heads/{name}");
        self.ensure_no_branch(name)?;
        let follows = self.to_follow(start, track)?;
        let commit = match start {
            Some(start) => self.branch_point(start)?,
            None => {
                let head = self.store.refs.resolve(&self.head_branch()?)?;
                head.ok_or("cannot create a branch before the first commit")?
            }
        };
        self.commit_refs_only(
            "branch",
            &[RefChange {
                name: full,
                old: None,
                new: Some(RefTarget::Oid(commit)),
            }],
        )?;
        if let Some(followed) = follows {
            writeln!(out, "{}", self.follow(name, &followed)?)?;
        }
        Ok(())
    }

    /// A ref that keeps git from having the ref `full`: git keeps a ref
    /// in a file of its name, so none lies beneath another, and an
    /// export has no place for two that do. `but` is one that goes away
    /// as `full` comes.
    pub(in crate::native) fn ref_in_the_way(
        &self,
        full: &str,
        but: Option<&str>,
    ) -> Option<String> {
        let above = full.match_indices('/').map(|(at, _)| &full[..at]);
        let above = above.filter(|above| self.store.refs.get(above).is_some());
        let within = format!("{full}/");
        let beneath = self.store.refs.iter().map(|(other, _)| other);
        let beneath = beneath.filter(|other| other.starts_with(&within));
        let mut found = above.chain(beneath).filter(|other| Some(*other) != but);
        found.next().map(str::to_owned)
    }

    /// Refuses, in git's words, a new ref `full` that [`Self::ref_in_the_way`]
    /// finds a ref in the way of.
    pub(in crate::native) fn ensure_no_ref_in_the_way(&self, full: &str) -> Res<()> {
        match self.ref_in_the_way(full, None) {
            None => Ok(()),
            Some(other) => Err(settings::fatal(format!(
                "cannot lock ref '{full}': '{other}' exists; cannot create '{full}'"
            ))),
        }
    }

    /// Refuses the branch a flow starts where one has its name, or git
    /// has no place for it beside those there are.
    pub(in crate::native) fn ensure_flow_branch_free(&self, name: &str) -> Res<()> {
        let full = format!("refs/heads/{name}");
        if self.store.refs.get(&full).is_some() {
            return Err(crate::machine::Failure::refusal(
                "precondition_failed",
                format!("a branch named '{name}' already exists"),
            )
            .into());
        }
        self.ensure_no_ref_in_the_way(&full)
    }

    /// Refuses, in git's words, a new branch by a `name` one has.
    pub(super) fn ensure_no_branch(&self, name: &str) -> Res<()> {
        let full = format!("refs/heads/{name}");
        if self.store.refs.get(&full).is_none() {
            return self.ensure_no_ref_in_the_way(&full);
        }
        let said = format!("a branch named '{name}' already exists");
        let refusal = crate::machine::Failure::refusal("precondition_failed", said);
        Err(Box::new(crate::machine::Failure {
            exit_code: 128,
            ..refusal
        }))
    }

    /// The commit `start` names for `alt branch` to make a branch at, or
    /// git's words for what names none.
    pub(super) fn branch_point(&self, start: &str) -> Res<ObjectId> {
        if let Some(commit) = self.commit_named(start)? {
            return Ok(commit);
        }
        let repo = self.store.git_view()?;
        let spec = pathspec::at_head(&self.head_ref, start);
        let Some(named) = repo.rev_parse(&spec)? else {
            return Err(settings::fatal(format!(
                "not a valid object name: '{start}'"
            )));
        };
        let (object, peeled) = repo.peel(named)?;
        let kind = match peeled.kind {
            ObjectKind::Blob => "blob",
            ObjectKind::Tree => "tree",
            ObjectKind::Tag => "tag",
            ObjectKind::Commit => "commit",
        };
        let said = format!(
            "error: object {object} is a {kind}, not a commit
\
             fatal: not a valid branch point: '{start}'\n"
        );
        Err(said::refused(&said, 128))
    }

    /// The remote-tracking branch `start` names, where it names one of a
    /// remote that is known: the remote, and the branch as the remote
    /// has it. A branch made there follows it, as by git.
    pub(super) fn followed(&self, start: &str) -> Res<Option<Followed>> {
        let tried = [
            start.to_owned(),
            format!("refs/{start}"),
            format!("refs/tags/{start}"),
            format!("refs/heads/{start}"),
            format!("refs/remotes/{start}"),
            format!("refs/remotes/{start}/HEAD"),
        ];
        // a symbolic ref is taken for the ref it names, as git dwims one
        let found = tried
            .iter()
            .find_map(|name| match self.store.refs.get(name)? {
                RefTarget::Symbolic(to) => Some(to.clone()),
                RefTarget::Oid(_) => Some(name.clone()),
            });
        let Some(rest) = found
            .as_deref()
            .and_then(|name| name.strip_prefix("refs/remotes/"))
        else {
            return Ok(None);
        };
        let remotes = self.read_remotes()?;
        let there = |remote: &&Remote| {
            let branch = rest.strip_prefix(remote.name.as_str());
            branch.is_some_and(|branch| branch.starts_with('/'))
        };
        let of = remotes.iter().filter(there).max_by_key(|r| r.name.len());
        Ok(of.map(|remote| Followed {
            remote: remote.name.clone(),
            branch: rest[remote.name.len() + 1..].to_owned(),
        }))
    }

    /// The remote-tracking branch `<remote>/<name>`, where one remote
    /// alone has a branch `name`: what a checkout of a name that is no
    /// branch here makes a branch of, as by git.
    pub fn tracked_by_one_remote(&self, name: &str) -> Res<Option<String>> {
        let remotes = self.read_remotes()?;
        let tracking = remotes
            .iter()
            .map(|remote| format!("{}/{name}", remote.name));
        let mut there =
            tracking.filter(|at| self.store.refs.get(&format!("refs/remotes/{at}")).is_some());
        let first = there.next();
        Ok(first.filter(|_| there.next().is_none()))
    }

    /// Has the branch `name` follow `followed`, in the configuration alt
    /// keeps, and returns git's line for it.
    pub(super) fn follow(&mut self, name: &str, followed: &Followed) -> Res<String> {
        let repo = self.store.git_view()?;
        let Followed { remote, branch } = followed;
        crate::config_cmd::set(&repo, &format!("branch.{name}.remote"), remote)?;
        let merge = format!("refs/heads/{branch}");
        crate::config_cmd::set(&repo, &format!("branch.{name}.merge"), &merge)?;
        Ok(match remote.as_str() {
            "." => format!("branch '{name}' set up to track '{branch}'."),
            _ => format!("branch '{name}' set up to track '{remote}/{branch}'."),
        })
    }
}

impl NativeRepo<'_> {
    /// The branch this workspace was on before the one it is on, by its
    /// short name; `None` where it was on no other.
    pub fn branch_left(&self) -> Res<Option<String>> {
        Ok(self.store.git_view()?.branch_before(&self.head_ref, 0)?)
    }
}
