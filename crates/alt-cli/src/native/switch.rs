//! `alt switch`: HEAD at another branch, with the files of its commit.
//! What is not committed goes along where the two commits agree on the
//! path, as it does for git.

use super::*;

mod carried;
mod detach;
mod forced;
mod limited;
mod made;
pub(super) use carried::{MERGE, SWITCH, Words};
pub use forced::Local;

/// How a switch makes the branch it goes to.
#[derive(Clone, Copy)]
pub struct Create<'a> {
    /// where the branch starts, the current commit where nothing is named
    pub start: Option<&'a str>,
    /// a branch of the name is put there, as by `-C`
    pub over: bool,
    /// the files are merged, and what is left that differs said, also
    /// where no start is named, as `checkout -B` does and `switch -C`
    /// does not
    pub merged: bool,
}

impl<'a> Create<'a> {
    /// A branch made by `switch -c` or `switch -C`.
    pub fn by_switch(start: Option<&'a str>, over: bool) -> Self {
        let merged = false;
        Create {
            start,
            over,
            merged,
        }
    }

    /// A branch made by `checkout -b` or `checkout -B`.
    pub fn by_checkout(start: Option<&'a str>, over: bool) -> Self {
        let merged = true;
        Create {
            start,
            over,
            merged,
        }
    }
}

/// Says of each path what is left at it that differs from the commit
/// switched to; a command that answers in JSON has no place for it.
fn say_left(changes: &[(char, BString)], json: bool, out: &mut impl Write) -> Res<()> {
    for (letter, path) in changes.iter().filter(|_| !json) {
        writeln!(out, "{letter}\t{path}")?;
    }
    Ok(())
}

/// Says that HEAD is at the branch `name`: `human`, as git does on its
/// standard error, or `{schema_version, branch, result}`.
fn say_switched(
    name: &str,
    (result, human): (&str, &str),
    said: Said,
    out: &mut impl Write,
) -> Res<()> {
    if said.json {
        use crate::json::Json;
        let fields = vec![("branch", Json::str(name)), ("result", Json::str(result))];
        crate::json::emit(out, fields)?;
    } else if !said.quiet {
        crate::diagnostics::emit(format!("{human}\n").as_bytes())?;
    }
    Ok(())
}

impl NativeRepo<'_> {
    /// `alt switch` as the command of that name: refused while a merge,
    /// a rebase, a cherry-pick or a revert is under way, as by git, which
    /// `checkout` is not.
    pub fn switch_command(
        &mut self,
        name: &str,
        create: Option<Create>,
        local: Local,
        said: Said,
        out: &mut impl Write,
    ) -> Res<()> {
        self.ensure_may_switch()?;
        self.switch(name, create, local, said, out)
    }

    /// Refuses a switch while a merge, a rebase, a cherry-pick or a
    /// revert is under way, as git does.
    pub fn ensure_may_switch(&self) -> Res<()> {
        use in_progress::OperationKind;
        let (doing, command) = match self.operation_kind()? {
            Some(OperationKind::Merge) => ("merging", "merge"),
            Some(OperationKind::Rebase) => ("rebasing", "rebase"),
            Some(OperationKind::CherryPick) => ("cherry-picking", "cherry-pick"),
            Some(OperationKind::Revert) => ("reverting", "revert"),
            Some(OperationKind::Bisect) | None => return Ok(()),
        };
        let said = format!(
            "fatal: cannot switch branch while {doing}\n\
             Consider \"git {command} --quit\" or \"git worktree add\".\n"
        );
        Err(said::refused(&said, 128))
    }

    /// `alt switch <name>`: point HEAD at branch `name` and materialize its
    /// tree into the working tree. `-c` creates the branch first, at the
    /// current commit or at the one named for it to start at. What is not
    /// committed goes as `local` says. Leaving a detached HEAD says what
    /// is left behind, unless quiet.
    pub fn switch(
        &mut self,
        name: &str,
        create: Option<Create>,
        local: Local,
        said: Said,
        out: &mut impl Write,
    ) -> Res<()> {
        let json = said.json;
        let full = format!("refs/heads/{name}");
        // as git: what is under way is checked out of by force alone
        if local != Local::Forced {
            self.ensure_no_merge_in_progress("switch")?;
        }
        self.ensure_may_switch_to(name, &full, create.is_some_and(|c| !c.over))?;
        let busy = self.operation_kind()?;
        // as git: a pick that waits for its commit is given up with the
        // branch it was begun on
        self.clear_cherry_pick()?;
        let current = self.head_branch()?;
        let before = self.store.refs.resolve(&current)?;
        // as git: the upstream told of is the one the branch had before
        let there = self.store.refs.get(&full).is_some();
        let upstream = self.upstream_ref(name)?.filter(|_| there);
        let at = (name, full.as_str(), current.as_str());
        let ((result, human), follows) = self.switch_moved(at, create, local, json, out)?;
        if current == self.head_ref && !said.quiet && !json {
            self.say_left_behind(before, self.store.refs.resolve(&full)?)?;
        }
        say_switched(name, (result, &human), said, out)?;
        if local == Local::Forced {
            self.say_given_up(busy, said.quiet || json)?;
        }
        if let Some(followed) = follows {
            let said = self.follow(name, &followed)?;
            if !json {
                writeln!(out, "{said}")?;
            }
        }
        match (upstream, self.store.refs.resolve(&full)?) {
            (Some(upstream), Some(ours)) if !json => self.say_beside(&upstream, ours, out),
            _ => Ok(()),
        }
    }

    /// The moves of [`switch`](Self::switch) to the branch `name`, `full`,
    /// from `current`: what it did, the line git says of it, and the
    /// branch of a remote the branch is to follow.
    fn switch_moved(
        &mut self,
        (name, full, current): (&str, &str, &str),
        create: Option<Create>,
        local: Local,
        json: bool,
        out: &mut impl Write,
    ) -> Res<((&'static str, String), Option<branch::Followed>)> {
        let there = self.store.refs.get(full).is_some();
        // as git: `switch -c` with no start does not touch the files
        let local = match create {
            Some(c) if c.start.is_none() && !c.merged => Local::Carried,
            _ => local,
        };
        let mut follows = None;
        let done = if let Some(create) = create.filter(|c| c.over && there) {
            let changes = self.switch_reset(name, full, current, create.start, local)?;
            let quiet = json || !(create.merged || create.start.is_some());
            say_left(&changes, quiet, out)?;
            // as git: put at a branch of a remote, it follows that one
            if let Some(start) = create.start {
                follows = self.followed(start)?;
            }
            match full == current {
                true => ("reset", format!("Reset branch '{name}'")),
                false => ("reset", format!("Switched to and reset branch '{name}'")),
            }
        } else if let Some(create) = create {
            let changes = self.switch_create_at(name, full, current, create.start, local)?;
            say_left(&changes, json, out)?;
            if let Some(start) = create.start {
                follows = self.followed(start)?;
            }
            ("created", format!("Switched to a new branch '{name}'"))
        } else if !there {
            // git ends with 128 here, as it does for any fatal error
            let said = format!("invalid reference: {name}");
            let refusal = crate::machine::Failure::refusal("precondition_failed", said);
            return Err(Box::new(crate::machine::Failure {
                exit_code: 128,
                ..refusal
            }));
        } else if full == current {
            if local != Local::Carried {
                self.switch_to(full, current, None, local)?;
            }
            ("already_on", format!("Already on '{name}'"))
        } else {
            let changes = self.switch_to(full, current, None, local)?;
            say_left(&changes, json, out)?;
            ("switched", format!("Switched to branch '{name}'"))
        };
        Ok((done, follows))
    }

    /// git's lines of how the branch switched to, at `ours`, stands
    /// beside its `upstream`.
    pub(in crate::native) fn say_beside(
        &self,
        upstream: &str,
        ours: ObjectId,
        out: &mut impl Write,
    ) -> Res<()> {
        let counted = super::branch::Counted {
            of_status: true,
            in_full: true,
        };
        let said = self.said_beside(upstream, ours, counted)?;
        Ok(out.write_all(said.as_bytes())?)
    }

    /// Moves HEAD from the branch `current` to the branch `full`, which
    /// is made at `new` or put there where that is given, and checks
    /// out what differs between their commits, what is not committed
    /// going as `local` says; what is left that differs from the commit
    /// switched to.
    pub(super) fn switch_to(
        &mut self,
        full: &str,
        current: &str,
        new: Option<ObjectId>,
        local: Local,
    ) -> Res<Vec<(char, BString)>> {
        let tree_of = |repo: &Self, commit: Option<ObjectId>| match commit {
            Some(commit) => repo.commit_entries(commit),
            None => Ok(Vec::new()), // unborn: the tree is empty
        };
        let target = match new {
            Some(commit) => tree_of(self, Some(commit))?,
            None => tree_of(self, self.store.refs.resolve(full)?)?,
        };
        if local != Local::Carried {
            let refs = self.switch_refs(full, new);
            self.discard_to(&refs, &target, local)?;
            return Ok(Vec::new());
        }
        let head = tree_of(self, self.store.refs.resolve(current)?)?;
        let old = self.merged_index()?;
        let (kept, changes) = self.carry(&head, &target, &old, &carried::SWITCH)?;
        let refs = self.switch_refs(full, new);
        self.commit_refs_checkout("switch", &refs, &old, &kept)?;
        Ok(changes)
    }

    /// The ref changes of a switch to the branch `full`, made at `new` or
    /// put there where that is given.
    fn switch_refs(&self, full: &str, new: Option<ObjectId>) -> Vec<RefChange> {
        let head_ref = self.head_ref.clone();
        let head_old = self.store.refs.get(&head_ref).cloned();
        let was = self.store.refs.get(full).cloned();
        let made = new.map(|commit| RefChange {
            name: full.to_owned(),
            old: was.clone(),
            new: Some(RefTarget::Oid(commit)),
        });
        let made = made.filter(|change| change.new != was);
        // HEAD detached at a commit is moved by `made` alone
        let detached = full == head_ref;
        let moved = RefChange {
            name: head_ref,
            old: head_old,
            new: Some(RefTarget::Symbolic(full.to_owned())),
        };
        let moved = Some(moved).filter(|change| change.new != change.old && !detached);
        made.into_iter().chain(moved).collect()
    }
}
