//! `alt workspace remove`: a workspace taken away with its tree, as `git
//! worktree remove` takes a working tree away. The branch it was on is
//! kept.

use super::place::resolved;
use super::*;
use crate::git_settings::fatal;

/// What is wrong with a tree registered for a workspace, and whether it
/// is still that workspace's.
struct Foreign {
    why: String,
    whose: Whose,
}

enum Whose {
    /// the workspace's, to be linked again
    Ours,
    /// a workspace's of another repository, which has it on record
    Theirs,
    Unknown,
}

/// A workspace taken away.
pub struct Removed {
    pub name: String,
    /// its tree, where that was left as another repository's
    pub left: Option<PathBuf>,
}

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

    /// What is wrong with the tree registered for the workspace `name`
    /// at `tree`, as git says it of a working tree that fails validation:
    /// a tree that is there must hold a `.alt` file naming this
    /// repository and this workspace. `None` for a tree that is gone.
    fn foreign_tree(&self, name: &str, tree: &Path) -> Res<Option<Foreign>> {
        if tree.symlink_metadata().is_err() {
            return Ok(None);
        }
        let marker = tree.join(".alt");
        let shown = marker.display();
        let other = |why: String| {
            let whose = Whose::Unknown;
            Ok(Some(Foreign { why, whose }))
        };
        let Ok(meta) = marker.symlink_metadata() else {
            return other(format!("'{shown}' does not exist"));
        };
        if !meta.is_file() {
            return other(format!("'{shown}' is not a .alt file"));
        }
        let ours =
            std::fs::canonicalize(self.store.alt_dir.parent().unwrap_or(&self.store.alt_dir))?;
        // git names the store as it has it: run in the default tree, by
        // where it is in that tree
        let run_in = std::env::current_dir().and_then(std::fs::canonicalize);
        let ws_dir = match run_in.is_ok_and(|at| at.starts_with(&ours)) {
            true => Path::new(".alt/workspaces").join(name),
            false => std::fs::canonicalize(self.store.alt_dir.join("workspaces").join(name))?,
        };
        let back = || {
            format!(
                "'{}' does not point back to '{}'",
                tree.display(),
                ws_dir.display()
            )
        };
        let Ok((root, named)) = parse_workspace_marker(&marker) else {
            return other(back());
        };
        let here = std::fs::canonicalize(tree)?;
        if Self::another_has(&root, &ours, &named, &here) {
            let (why, whose) = (back(), Whose::Theirs);
            return Ok(Some(Foreign { why, whose }));
        }
        // the tree of this workspace once the repository was moved, with
        // its old place empty or another repository there now: it keeps
        // all it has, and `workspace repair` links it again
        let kept = |why: String| {
            let whose = Whose::Ours;
            Ok(Some(Foreign { why, whose }))
        };
        match std::fs::canonicalize(&root) {
            Ok(root) if named == name && root == ours => Ok(None),
            Ok(root) if named == name && root.join(".alt/workspaces").join(name).is_dir() => {
                kept(back())
            }
            _ if named == name => kept(format!("'{shown}' is not a .alt file, error code 7")),
            _ => other(back()),
        }
    }

    /// Takes the workspace `given` names away: its HEAD, what the store
    /// keeps of it and its tree. Refused for the default workspace, and,
    /// unless `force`, for a tree that holds what is not committed. A
    /// tree that is no longer this workspace's is never touched: the
    /// workspace is let go and the removal refused, forced or not. A tree
    /// that names this workspace and a repository that is not there any
    /// more keeps all it has, to be linked again. The removal succeeds
    /// where another repository has the tree on record as its own.
    pub fn remove_workspace(&mut self, given: &str, force: bool) -> Res<Removed> {
        let (name, tree) = self.workspace_named(given)?;
        let foreign = self.foreign_tree(&name, &tree)?;
        if let Some(Foreign {
            why,
            whose: Whose::Ours,
        }) = &foreign
        {
            return Err(fatal(format!(
                "validation failed, cannot remove working tree: {why}"
            )));
        }
        if foreign.is_none() && !force && !self.workspace_is_clean(&name)? {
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
        if foreign.is_none() {
            let gone = |removed: std::io::Result<()>| match removed {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
            // the marker goes first: a tree left half removed is no workspace
            gone(crate::durable::remove_file(tree.join(".alt")))?;
            gone(crate::durable::remove_dir_all(&tree))?;
        }
        let ws_dir = self.store.alt_dir.join("workspaces").join(&name);
        if ws_dir.exists() {
            crate::durable::remove_dir_all(&ws_dir)?;
        }
        match foreign {
            Some(Foreign {
                whose: Whose::Theirs,
                ..
            }) => {
                let left = Some(tree);
                Ok(Removed { name, left })
            }
            Some(Foreign { why, .. }) => Err(fatal(format!(
                "validation failed, cannot remove working tree: {why}"
            ))),
            None => Ok(Removed { name, left: None }),
        }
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
        let Removed { name, left } = self.remove_workspace(given, force)?;
        if json {
            use crate::json::Json;
            let mut said = vec![("removed", Json::str(&name))];
            if let Some(tree) = left {
                said.push(("left", Json::str(tree.to_string_lossy().as_bytes())));
            }
            crate::json::emit(out, said)?;
        } else if let Some(tree) = left {
            writeln!(
                out,
                "Removed workspace '{name}'; '{}' is another repository's and is left as it is",
                tree.display()
            )?;
        } else {
            writeln!(out, "Removed workspace '{name}'")?;
        }
        Ok(())
    }
}
