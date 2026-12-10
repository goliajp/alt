//! `alt workspace remove`: a workspace taken away with its tree, as `git
//! worktree remove` takes a working tree away. The branch it was on is
//! kept.

use super::place::resolved;
use super::*;
use crate::git_settings::fatal;

impl NativeRepo<'_> {
    /// The workspace `given` names, by its name or by the path of its
    /// tree, with where that tree is.
    fn workspace_named(&self, given: &str) -> Res<(String, PathBuf)> {
        let listed = self.list_workspaces()?;
        let main = || fatal(format!("'{given}' is a main working tree"));
        if let Some((name, tree, _)) = listed.iter().find(|(name, ..)| name == given) {
            return match name == DEFAULT_WORKSPACE {
                true => Err(main()),
                false => Ok((name.clone(), tree.clone())),
            };
        }
        let asked = resolved(Path::new(given))?;
        for (name, tree, _) in listed {
            if resolved(&tree)? == asked {
                return match name == DEFAULT_WORKSPACE {
                    true => Err(main()),
                    false => Ok((name, tree)),
                };
            }
        }
        Err(fatal(format!("'{given}' is not a working tree")))
    }

    /// Whether the tree of the workspace `name` holds nothing that is not
    /// committed: no change staged or not, no conflict, no untracked file.
    /// A tree that is gone holds nothing.
    fn workspace_is_clean(&mut self, name: &str) -> Res<bool> {
        let coord = Coord::for_name(&self.store.alt_dir, name)?;
        if coord.root.symlink_metadata().is_err() {
            return Ok(true);
        }
        let (id, request) = (self.id.clone(), self.request_id);
        let tree = NativeRepo::attach(&mut *self.store, coord, id, request);
        let state = tree.tree_state(alt_worktree::Untracked::Normal)?;
        let delta = &state.delta;
        Ok(state.staged.is_empty()
            && delta.changed.is_empty()
            && delta.deleted.is_empty()
            && delta.untracked.is_empty()
            && delta.unmerged.is_empty())
    }

    /// Takes the workspace `given` names away: its HEAD, what the store
    /// keeps of it and its tree. Refused for the default workspace, and,
    /// unless `force`, for a tree that holds what is not committed.
    /// Returns the name of the workspace.
    pub fn remove_workspace(&mut self, given: &str, force: bool) -> Res<String> {
        let (name, tree) = self.workspace_named(given)?;
        if !force && !self.workspace_is_clean(&name)? {
            let why = "contains modified or untracked files, use --force to delete it";
            return Err(fatal(format!("'{given}' {why}")));
        }
        let head_ref = format!("workspaces/{name}/HEAD");
        let old = self
            .store
            .refs
            .get(&head_ref)
            .cloned()
            .ok_or_else(|| fatal(format!("'{given}' is not a working tree")))?;
        self.commit_refs(
            "workspace",
            &[RefChange {
                name: head_ref,
                old: Some(old),
                new: None,
            }],
        )?;
        // the marker goes first: a tree left half removed is no workspace
        for gone in [
            crate::durable::remove_file(tree.join(".alt")),
            crate::durable::remove_dir_all(&tree),
        ] {
            match gone {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        let ws_dir = self.store.alt_dir.join("workspaces").join(&name);
        if ws_dir.exists() {
            crate::durable::remove_dir_all(&ws_dir)?;
        }
        Ok(name)
    }

    /// `alt workspace remove <name|path>`: drop the workspace and its tree,
    /// and report it.
    pub fn workspace_remove(
        &mut self,
        given: &str,
        force: bool,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let name = self.remove_workspace(given, force)?;
        if json {
            use crate::json::Json;
            crate::json::emit(out, vec![("removed", Json::str(&name))])?;
        } else {
            writeln!(out, "Removed workspace '{name}'")?;
        }
        Ok(())
    }
}
