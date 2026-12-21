//! `alt workspace repair [<path>…]`: the links between the repository and
//! the trees of its workspaces set right after either was moved, as `git
//! worktree repair` sets them. The repository keeps the place of each
//! tree in `workspaces/<name>/meta`; each tree names the repository and
//! itself in its `.alt` file.

use super::*;

/// What `repair` says on stderr: each link it set right and each tree it
/// could not, and whether there was any of those.
#[derive(Default)]
struct Said {
    text: String,
    failed: bool,
}

impl Said {
    fn repaired(&mut self, why: &str, path: &Path) {
        self.text += &format!("repair: {why}: {}\n", path.display());
    }

    fn failed(&mut self, why: &str, path: &Path) {
        self.text += &format!("error: {why}: {}\n", path.display());
        self.failed = true;
    }
}

impl NativeRepo<'_> {
    /// Repairs the named trees, or the current tree and this repository's
    /// registered trees when no paths were given.
    pub fn workspace_repair(&mut self, paths: &[PathBuf]) -> Res<()> {
        self.ensure_writable("workspace repair")?;
        let mut said = Said::default();
        let ours = self.our_root()?;
        if paths.is_empty() {
            self.repair_at(Path::new("."), &ours, None, &mut said)?;
            self.repair_trees(&ours, &mut said)?;
        } else {
            for path in paths {
                self.repair_at(path, &ours, None, &mut said)?;
            }
        }
        match said.failed {
            true => Err(said::refused(&said.text, 1)),
            false => Ok(crate::diagnostics::emit(said.text.as_bytes())?),
        }
    }

    /// The root of this repository, in full.
    fn our_root(&self) -> Res<PathBuf> {
        let alt_dir = &self.store.alt_dir;
        Ok(std::fs::canonicalize(alt_dir.parent().unwrap_or(alt_dir))?)
    }

    fn workspace_dir(root: &Path, name: &str) -> PathBuf {
        root.join(".alt").join("workspaces").join(name)
    }

    fn recorded_tree(directory: &Path) -> std::io::Result<PathBuf> {
        let meta = std::fs::read_to_string(directory.join("meta"))?;
        std::fs::canonicalize(meta.trim())
    }

    fn repair_at(
        &self,
        path: &Path,
        ours: &Path,
        registered: Option<&str>,
        said: &mut Said,
    ) -> Res<()> {
        let Ok(tree) = std::fs::canonicalize(path) else {
            said.failed("not a valid path", path);
            return Ok(());
        };
        if tree == ours {
            return Ok(());
        }
        let marker = tree.join(".alt");
        match marker.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                said.failed("unable to locate repository; .alt is not a file", &marker);
                return Ok(());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                said.failed("unable to locate repository; .alt file broken", &marker);
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        }
        let Ok((root, name)) = parse_workspace_marker(&marker) else {
            said.failed("unable to locate repository; .alt file broken", &marker);
            return Ok(());
        };
        if check_workspace_name(&name).is_err() || registered.is_some_and(|kept| kept != name) {
            said.failed(".alt file names a different workspace", &marker);
            return Ok(());
        }
        let directory = Self::workspace_dir(ours, &name);
        if !directory.is_dir() || Self::owned_elsewhere(&root, ours, &name, &tree, &directory)? {
            said.failed(".alt file does not belong to this workspace", &marker);
            return Ok(());
        }
        if Self::still_linked_elsewhere(ours, &name, &tree, &directory)? {
            said.failed("workspace is still linked to its registered tree", &tree);
            return Ok(());
        }
        let meta = directory.join("meta");
        let why = match std::fs::read_to_string(&meta) {
            Err(_) => Some("meta unreadable"),
            Ok(kept) if Path::new(kept.trim()) != tree => Some("meta incorrect"),
            Ok(_) => None,
        };
        if let Some(why) = why {
            said.repaired(why, &meta);
        } else if root != ours {
            said.repaired(".alt file broken", &tree);
        } else {
            return Ok(());
        }
        self.link_workspace(&name, &tree, ours)?;
        Ok(())
    }

    fn owned_elsewhere(
        root: &Path,
        ours: &Path,
        name: &str,
        tree: &Path,
        directory: &Path,
    ) -> Res<bool> {
        let root = match std::fs::canonicalize(root) {
            Ok(root) if root == ours => return Ok(false),
            Ok(root) => root,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let former = Self::workspace_dir(&root, name);
        match former.symlink_metadata() {
            Ok(_) => {
                // A recycled repository path may keep the same name at a different tree.
                Ok(
                    !(Self::recorded_tree(directory).is_ok_and(|here| here == tree)
                        && Self::recorded_tree(&former).is_ok_and(|there| there != tree)),
                )
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(root.join(".alt").exists()
                    && !Self::recorded_tree(directory).is_ok_and(|here| here == tree))
            }
            Err(error) => Err(error.into()),
        }
    }

    fn still_linked_elsewhere(ours: &Path, name: &str, tree: &Path, directory: &Path) -> Res<bool> {
        let registered = match Self::recorded_tree(directory) {
            Ok(registered) => registered,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        if registered == tree {
            return Ok(false);
        }
        let marker = registered.join(".alt");
        match marker.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        }
        let (root, linked) = parse_workspace_marker(&marker)?;
        Ok(linked == name && !Self::owned_elsewhere(&root, ours, name, &registered, directory)?)
    }

    fn repair_trees(&self, ours: &Path, said: &mut Said) -> Res<()> {
        for (name, tree, _) in self.list_workspaces()?.into_iter().skip(1) {
            // a tree that is gone is set right by naming where it went
            if tree.symlink_metadata().is_err() {
                continue;
            }
            if !tree.is_dir() {
                said.failed("not a directory", &tree);
                continue;
            }
            self.repair_at(&tree, ours, Some(&name), said)?;
        }
        Ok(())
    }

    /// Has this repository at `root` keep the tree of the workspace
    /// `name` at `tree`, and the tree name them both.
    fn link_workspace(&self, name: &str, tree: &Path, root: &Path) -> Res<()> {
        let ws_dir = self.store.alt_dir.join("workspaces").join(name);
        let (tree_named, root_named) = (
            tree.to_str().ok_or("non-utf8 worktree path")?,
            root.to_str().ok_or("non-utf8 repo path")?,
        );
        crate::durable::write(ws_dir.join("meta"), tree_named)?;
        crate::durable::write(tree.join(".alt"), format!("{root_named}\n{name}\n"))?;
        Ok(())
    }
}
