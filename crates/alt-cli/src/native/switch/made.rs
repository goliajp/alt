//! The branch a switch makes, or puts elsewhere, before it goes to it.

use super::*;

impl NativeRepo<'_> {
    /// The moves of a switch that makes the branch `name`, or puts it
    /// where it is to start where it is there and may be put elsewhere:
    /// what it did, the line git says of it, and the branch of a remote
    /// the branch is to follow.
    pub(super) fn switch_made(
        &mut self,
        (name, full, current): (&str, &str, &str),
        create: Create,
        local: Local,
        json: bool,
        out: &mut impl Write,
    ) -> Res<((&'static str, String), Option<branch::Followed>)> {
        let there = self.store.refs.get(full).is_some();
        // as git: `switch -c` with no start does not touch the files
        let local = match create.start.is_none() && !create.merged {
            true => Local::Carried,
            false => local,
        };
        let done = if create.over && there {
            let changes = self.switch_reset(name, full, current, create.start, local)?;
            let quiet = json || !(create.merged || create.start.is_some());
            say_left(&changes, quiet, out)?;
            match full == current {
                true => ("reset", format!("Reset branch '{name}'")),
                false => ("reset", format!("Switched to and reset branch '{name}'")),
            }
        } else {
            let changes = self.switch_create_at(name, full, current, create.start, local)?;
            say_left(&changes, json, out)?;
            ("created", format!("Switched to a new branch '{name}'"))
        };
        // as git: put at a branch of a remote, it follows that one
        let follows = match create.start {
            Some(start) => self.followed(start)?,
            None => None,
        };
        Ok((done, follows))
    }

    /// Creates the branch `full` at the commit `start` names, the current
    /// one where nothing is named, and moves HEAD to it as a switch to a
    /// branch there would, what is not committed going as `local` says;
    /// what is left that differs from that commit.
    pub(super) fn switch_create_at(
        &mut self,
        name: &str,
        full: &str,
        current: &str,
        start: Option<&str>,
        local: Local,
    ) -> Res<Vec<(char, BString)>> {
        check_branch_name(name)?;
        self.ensure_no_branch(name)?;
        let commit = match start {
            Some(start) => self
                .commit_named(start)?
                .ok_or_else(|| settings::fatal(format!("invalid reference: {start}")))?,
            None => match self.store.refs.resolve(current)? {
                Some(commit) if local != Local::Carried => commit,
                _ => return self.switch_create(full, current).map(|()| Vec::new()),
            },
        };
        self.switch_to(full, current, Some(commit), local)
    }

    /// Creates the branch `full` at the current commit and moves HEAD to
    /// it. The working tree and the index carry over unchanged, so no
    /// checkout is needed.
    fn switch_create(&mut self, full: &str, current: &str) -> Res<()> {
        if let Some(commit) = self.store.refs.resolve(current)? {
            // non-terminal tx of switch-with-create: the move_head below
            // is the one that carries this command's idempotency key.
            // Told as of a switch, it is a branch made where the head is.
            self.commit_refs(
                "switch",
                &[RefChange {
                    name: full.to_owned(),
                    old: None,
                    new: Some(RefTarget::Oid(commit)),
                }],
            )?;
        }
        self.move_head(current, full)
    }

    /// `switch -C`: puts the branch `full`, which there is, at the commit
    /// `start` names, the current one where nothing is named, and moves
    /// HEAD to it as a switch would; what is left that differs from that
    /// commit.
    pub(super) fn switch_reset(
        &mut self,
        name: &str,
        full: &str,
        current: &str,
        start: Option<&str>,
        local: Local,
    ) -> Res<Vec<(char, BString)>> {
        if full != current
            && let Some(at) = self.held_at(full, false)?
        {
            let said = format!("'{name}' is already used by worktree at '{}'", at.display());
            return Err(settings::fatal(said));
        }
        let commit = match start {
            Some(start) => self.commit_named(start)?,
            None => self.store.refs.resolve(current)?,
        };
        let nothing = || settings::fatal(format!("invalid reference: {}", start.unwrap_or("HEAD")));
        let commit = commit.ok_or_else(nothing)?;
        if self.store.refs.resolve(full)? != Some(commit) {
            self.ensure_may_move(name)?;
        }
        self.switch_to(full, current, Some(commit), local)
    }
}
