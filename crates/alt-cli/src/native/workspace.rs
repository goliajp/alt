//! Parallel workspaces: create, remove, repair, list, and the rule that a branch
//! is checked out in at most one of them.

use super::*;

mod list;
mod place;
mod remove;
mod repair;
mod rules;

pub(super) use rules::{
    check_workspace_name, is_workspace_head, one_workspace_per_branch, parse_workspace_marker,
};

/// A workspace that is not made, said before anything is.
fn refused(why: String) -> Box<dyn std::error::Error> {
    crate::machine::Failure::refusal("precondition_failed", why).into()
}

/// What the HEAD of a workspace being made is put on.
#[derive(Clone, Copy)]
pub(in crate::native) enum Start<'a> {
    /// a branch there is
    Branch(&'a str),
    /// a branch made at the commit in the same ref transaction
    Made(&'a str, ObjectId),
    /// the commit, on no branch
    Detached(ObjectId),
}

impl NativeRepo<'_> {
    /// `alt workspace add <name> <path>`: create a parallel workspace whose
    /// working tree is `worktree`, checked out on `branch`. The HEAD is a
    /// per-workspace ref in the shared store, so it is transactional and
    /// undoable; the index and working tree are this workspace's alone.
    pub fn create_workspace(&mut self, name: &str, worktree: &Path, branch: &str) -> Res<()> {
        self.create_workspace_with(name, worktree, Start::Branch(branch), false)?;
        Ok(())
    }

    /// The ref changes that make the HEAD `head_ref` of a new workspace
    /// as `start` has it, and the commit it is at.
    fn started(&self, head_ref: &str, start: Start) -> Res<(Vec<RefChange>, ObjectId)> {
        let mut changes = Vec::new();
        let (target, commit) = match start {
            Start::Made(branch, at) => {
                let branch_ref = format!("refs/heads/{branch}");
                if self.store.refs.get(&branch_ref).is_some() {
                    return Err(refused(format!("a branch named '{branch}' already exists")));
                }
                changes.push(RefChange {
                    name: branch_ref.clone(),
                    old: None,
                    new: Some(RefTarget::Oid(at)),
                });
                (RefTarget::Symbolic(branch_ref), at)
            }
            Start::Branch(branch) => {
                let branch_ref = format!("refs/heads/{branch}");
                if let Some((at, _)) = self.busy_at(&branch_ref, true)? {
                    let at = at.display();
                    let said = format!("'{branch}' is already used by worktree at '{at}'");
                    return Err(settings::fatal(said));
                }
                let known = self.store.refs.resolve(&branch_ref)?;
                let at = known.ok_or_else(|| refused(format!("invalid reference: {branch}")))?;
                (RefTarget::Symbolic(branch_ref), at)
            }
            Start::Detached(at) => (RefTarget::Oid(at), at),
        };
        changes.push(RefChange {
            name: head_ref.to_owned(),
            old: None,
            new: Some(target),
        });
        Ok((changes, commit))
    }

    /// The HEAD of a new workspace `name`, refused where the repository
    /// takes no writes or the name is no name or taken.
    fn free_workspace_head(&mut self, name: &str) -> Res<String> {
        self.ensure_writable("workspace add")?;
        check_workspace_name(name)?;
        let head_ref = format!("workspaces/{name}/HEAD");
        if self.store.refs.get(&head_ref).is_some() {
            let said = format!("a workspace named '{name}' already exists");
            return Err(refused(said));
        }
        Ok(head_ref)
    }

    /// [`create_workspace`](Self::create_workspace), with the HEAD put
    /// on what `start` names: the commit the workspace is made at. Where
    /// told to `prepare`, says so as `git worktree add` does once what
    /// git has no word for is found free.
    fn create_workspace_with(
        &mut self,
        name: &str,
        worktree: &Path,
        start: Start,
        prepare: bool,
    ) -> Res<ObjectId> {
        let head_ref = self.free_workspace_head(name)?;
        if prepare {
            self.say_preparing(start)?;
        }
        // as git: where the tree goes is looked at before what it is on
        let (abs, repo_root, ws_dir) = self.workspace_place(name, worktree)?;
        let (changes, commit) = self.started(&head_ref, start)?;
        // fail before touching the disk; the ref store re-checks under its lock
        let refs: std::collections::BTreeMap<_, _> = self
            .store
            .refs
            .iter()
            .map(|(n, t)| (n.to_owned(), t.clone()))
            .collect();
        one_workspace_per_branch(&self.head_ref, &refs, &changes)?;

        // Check the destination before publishing either its marker or HEAD.
        let target = self.commit_entries(commit)?;
        let child = Coord {
            root: abs.clone(),
            workspace: name.to_owned(),
            head_ref,
            index_path: ws_dir.join("index"),
            prefix: String::new(),
        };
        let preview = child.clone();
        self.make_tree_for(preview, &target)?;
        std::fs::create_dir_all(&ws_dir)?;
        crate::durable::write(
            ws_dir.join("meta"),
            abs.to_str().ok_or("non-utf8 worktree path")?,
        )?;
        // a `.alt` *file* in the working tree points back at the repo, so
        // commands run from inside it auto-select this workspace (git-worktree
        // style). scan_worktree skips `.alt` by name, so it is not content.
        crate::durable::write(
            abs.join(".alt"),
            format!(
                "{}\n{name}\n",
                repo_root.to_str().ok_or("non-utf8 repo path")?
            ),
        )?;

        // point this workspace's HEAD at the branch or the commit (one ref
        // transaction); if the store refuses it, the markers above must not
        // outlive it
        if let Err(error) = self.commit_refs("workspace", &changes) {
            let cleanup = crate::durable::remove_file(abs.join(".alt"))
                .and_then(|()| crate::durable::remove_dir_all(&ws_dir));
            if let Err(cleanup) = cleanup {
                return Err(crate::machine::Failure::unknown(format!(
                    "{error}; workspace marker cleanup failed: {cleanup}"
                ))
                .into());
            }
            return Err(error);
        }

        // materialize the branch tree into the new working tree + index by
        // attaching a child view (sharing this store) and checking out from an
        // empty base
        let mut ws = NativeRepo::attach(&mut *self.store, child, self.id.clone(), self.request_id);
        let target = ws.commit_entries(commit)?;
        ws.checkout(&[], &target)?;
        Ok(commit)
    }

    /// All workspaces: the default plus every registered named one, as
    /// `(name, working-tree path, is-current)`.
    pub fn list_workspaces(&self) -> Res<Vec<(String, PathBuf, bool)>> {
        let mut out = vec![(
            DEFAULT_WORKSPACE.to_owned(),
            self.store
                .alt_dir
                .parent()
                .unwrap_or(&self.store.alt_dir)
                .to_path_buf(),
            self.workspace == DEFAULT_WORKSPACE,
        )];
        let ws_root = self.store.alt_dir.join("workspaces");
        if let Ok(entries) = std::fs::read_dir(&ws_root) {
            let mut named: Vec<_> = entries.filter_map(|e| e.ok()).collect();
            named.sort_by_key(|e| e.file_name());
            for entry in named {
                let name = entry.file_name().to_string_lossy().into_owned();
                let meta = entry.path().join("meta");
                if let Ok(worktree) = std::fs::read_to_string(&meta) {
                    out.push((
                        name.clone(),
                        PathBuf::from(worktree.trim()),
                        self.workspace == name,
                    ));
                }
            }
        }
        Ok(out)
    }

    /// `alt workspace add <name> <path> [<rev>] [--detach]`: create the
    /// workspace on the branch `rev` names, or on a new branch `<name>` at
    /// the current commit where no `rev` is given; on no branch, at the
    /// commit, where `detach` or where `rev` names a commit and no branch.
    /// Said as `git worktree add` says it.
    pub fn workspace_add(
        &mut self,
        name: &str,
        path: &Path,
        rev: Option<&str>,
        detach: bool,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let start = self.start_of(name, rev, detach)?;
        let commit = self.create_workspace_with(name, path, start, !json)?;
        if json {
            use crate::json::Json;
            let branch = match start {
                Start::Branch(branch) | Start::Made(branch, _) => Json::str(branch),
                Start::Detached(_) => Json::Null,
            };
            crate::json::emit(
                out,
                vec![
                    ("workspace", Json::str(name)),
                    ("branch", branch),
                    ("path", Json::str(path.to_string_lossy().as_bytes())),
                ],
            )?;
        } else {
            // as the `reset --hard` git runs in the new tree says it
            let short = self.store.odb.abbrev()?.of(&commit)?;
            writeln!(out, "HEAD is now at {short} {}", self.title_of(commit)?)?;
        }
        Ok(())
    }

    /// `Preparing worktree (…)` on stderr, naming what the HEAD of the
    /// workspace being made is put on.
    fn say_preparing(&self, start: Start) -> Res<()> {
        let preparing = match start {
            Start::Branch(branch) => format!("checking out '{branch}'"),
            Start::Made(branch, _) => format!("new branch '{branch}'"),
            Start::Detached(at) => {
                format!("detached HEAD {}", self.store.odb.abbrev()?.of(&at)?)
            }
        };
        let said = format!("Preparing worktree ({preparing})\n");
        crate::diagnostics::emit(said.as_bytes())?;
        Ok(())
    }

    /// What the HEAD of the workspace `name` being made is put on: the
    /// local branch `rev` names unless told to `detach`, else the commit
    /// it names; with no `rev`, the branch `name` where there is one, else
    /// a new branch `name` at the current commit, or that commit where
    /// told to `detach`.
    fn start_of<'a>(&self, name: &'a str, rev: Option<&'a str>, detach: bool) -> Res<Start<'a>> {
        let current = || -> Res<ObjectId> {
            let at = self.store.refs.resolve(&self.head_branch()?)?;
            Ok(at.ok_or("no commit to start the workspace from")?)
        };
        let branch_named = |rev: &str| {
            let full = format!("refs/heads/{rev}");
            !detach && self.store.refs.get(&full).is_some()
        };
        Ok(match rev {
            Some(branch) if branch_named(branch) => Start::Branch(branch),
            Some(rev) => Start::Detached(self.commit_to_start(rev, detach)?),
            // as `git worktree add` takes the branch the tree is named after
            None if branch_named(name) => Start::Branch(name),
            // the current branch is checked out here already, so the new
            // workspace gets its own, at this commit
            None if !detach => Start::Made(name, current()?),
            None => Start::Detached(current()?),
        })
    }

    /// The commit `rev` names, for a workspace to start at; refused as
    /// `git worktree add` refuses a name that is no commit, which looks the
    /// name up twice where it is not told to detach and says so each time.
    fn commit_to_start(&self, rev: &str, detach: bool) -> Res<ObjectId> {
        match self.object_named(rev)? {
            Some((commit, ObjectKind::Commit)) => Ok(commit),
            Some((object, kind)) => {
                let said = format!("error: object {object} is a {kind}, not a commit\n");
                let said = said.repeat(if detach { 1 } else { 2 });
                crate::diagnostics::emit(said.as_bytes())?;
                Err(settings::fatal(format!("invalid reference: {rev}")))
            }
            None => Err(settings::fatal(format!("invalid reference: {rev}"))),
        }
    }
}
