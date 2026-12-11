//! `alt switch`: HEAD at another branch, with the files of its commit.
//! What is not committed goes along where the two commits agree on the
//! path, as it does for git.

use super::*;

mod carried;
mod made;
pub(super) use carried::{MERGE, SWITCH, Words};

/// How a switch makes the branch it goes to.
#[derive(Clone, Copy)]
pub struct Create<'a> {
    /// where the branch starts, the current commit where nothing is named
    pub start: Option<&'a str>,
    /// a branch of the name is put there, as by `-C`
    pub over: bool,
}

/// Says of each path what is left at it that differs from the commit
/// switched to; a command that answers in JSON has no place for it.
fn say_left(changes: &[(char, BString)], json: bool, out: &mut impl Write) -> Res<()> {
    for (letter, path) in changes.iter().filter(|_| !json) {
        writeln!(out, "{letter}\t{path}")?;
    }
    Ok(())
}

impl NativeRepo<'_> {
    /// `alt switch` as the command of that name: refused while a
    /// cherry-pick is under way, as by git, which `checkout` is not.
    pub fn switch_command(
        &mut self,
        name: &str,
        create: Option<Create>,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        if let Some(in_progress::OperationKind::CherryPick) = self.operation_kind()? {
            let said = "fatal: cannot switch branch while cherry-picking\n\
                            Consider \"git cherry-pick --quit\" or \"git worktree add\".\n";
            return Err(said::refused(said, 128));
        }
        self.switch(name, create, json, out)
    }

    /// `alt switch <name>`: point HEAD at branch `name` and materialize its
    /// tree into the working tree. `-c` creates the branch first, at the
    /// current commit or at the one named for it to start at. Staged
    /// and unstaged changes are kept where the commit switched to has the
    /// path as the current one has it; a change it would write over
    /// refuses the switch, with the paths named.
    pub fn switch(
        &mut self,
        name: &str,
        create: Option<Create>,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let full = format!("refs/heads/{name}");
        self.ensure_may_switch_to(name, &full)?;
        // as git: a pick that waits for its commit is given up with the
        // branch it was begun on
        self.clear_cherry_pick()?;
        let current = self.head_branch()?;
        let mut follows = None;
        let there = self.store.refs.get(&full).is_some();
        let (result, human) = if let Some(create) = create.filter(|c| c.over && there) {
            let changes = self.switch_reset(name, &full, &current, create.start)?;
            say_left(&changes, json, out)?;
            // as git: put at a branch of a remote, it follows that one
            if let Some(start) = create.start {
                follows = self.followed(start)?;
            }
            match full == current {
                true => ("reset", format!("Reset branch '{name}'")),
                false => ("reset", format!("Switched to and reset branch '{name}'")),
            }
        } else if let Some(create) = create {
            match create.start {
                None => self.switch_create(name, &full, &current)?,
                Some(start) => {
                    let changes = self.switch_create_at(name, &full, &current, start)?;
                    say_left(&changes, json, out)?;
                    follows = self.followed(start)?;
                }
            }
            ("created", format!("Switched to a new branch '{name}'"))
        } else if self.store.refs.get(&full).is_none() {
            // git ends with 128 here, as it does for any fatal error
            let said = format!("invalid reference: {name}");
            let refusal = crate::machine::Failure::refusal("precondition_failed", said);
            return Err(Box::new(crate::machine::Failure {
                exit_code: 128,
                ..refusal
            }));
        } else if full == current {
            ("already_on", format!("Already on '{name}'"))
        } else {
            let changes = self.switch_to(&full, &current, None)?;
            say_left(&changes, json, out)?;
            ("switched", format!("Switched to branch '{name}'"))
        };
        // emit either the human line or `{schema_version, branch, result}`
        if json {
            use crate::json::Json;
            crate::json::emit(
                out,
                vec![("branch", Json::str(name)), ("result", Json::str(result))],
            )?;
        } else {
            writeln!(out, "{human}")?;
        }
        if let Some(followed) = follows {
            let said = self.follow(name, &followed)?;
            if !json {
                writeln!(out, "{said}")?;
            }
        }
        Ok(())
    }

    /// Moves HEAD from the branch `current` to the branch `full`, which
    /// is made at `new` or put there where that is given, and checks
    /// out what differs between their commits; what is left that differs
    /// from the commit switched to.
    pub(super) fn switch_to(
        &mut self,
        full: &str,
        current: &str,
        new: Option<ObjectId>,
    ) -> Res<Vec<(char, BString)>> {
        let tree_of = |repo: &Self, commit: Option<ObjectId>| match commit {
            Some(commit) => repo.commit_entries(commit),
            None => Ok(Vec::new()), // unborn: the tree is empty
        };
        let head = tree_of(self, self.store.refs.resolve(current)?)?;
        let target = match new {
            Some(commit) => tree_of(self, Some(commit))?,
            None => tree_of(self, self.store.refs.resolve(full)?)?,
        };
        let index = self.index()?;
        if let Some(unmerged) = index.entries.iter().find(|e| e.stage() > 0) {
            let said = format!(
                "{}: needs merge\nerror: you need to resolve your current index first\n",
                unmerged.path
            );
            return Err(said::refused(&said, 1));
        }
        let old = index_entries(&index);
        let (kept, changes) = self.carry(&head, &target, &old, &carried::SWITCH)?;
        let head_ref = self.head_ref.clone();
        let head_old = self.store.refs.get(&head_ref).cloned();
        let was = self.store.refs.get(full).cloned();
        let made = new.map(|commit| RefChange {
            name: full.to_owned(),
            old: was.clone(),
            new: Some(RefTarget::Oid(commit)),
        });
        let made = made.filter(|change| change.new != was);
        let moved = RefChange {
            name: head_ref,
            old: head_old,
            new: Some(RefTarget::Symbolic(full.to_owned())),
        };
        let moved = Some(moved).filter(|change| change.new != change.old);
        let refs: Vec<RefChange> = made.into_iter().chain(moved).collect();
        self.commit_refs_checkout("switch", &refs, &old, &kept)?;
        Ok(changes)
    }
}
