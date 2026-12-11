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
    /// `alt workspace repair [<path>…]`: for each tree at `paths`, or
    /// where the command runs, the place this repository keeps of it set
    /// right; then the `.alt` file of each tree this repository keeps set
    /// right. Fails where any tree could not be.
    pub fn workspace_repair(&mut self, paths: &[PathBuf]) -> Res<()> {
        self.ensure_writable("workspace repair")?;
        let mut said = Said::default();
        let here = [PathBuf::from(".")];
        let paths = match paths.is_empty() {
            true => &here[..],
            false => paths,
        };
        for path in paths {
            self.repair_at(path, &mut said)?;
        }
        self.repair_trees(&mut said)?;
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

    /// Whether `root` holds a repository that keeps a workspace `name`.
    fn keeps_workspace(root: &Path, name: &str) -> bool {
        root.join(".alt").join("workspaces").join(name).is_dir()
    }

    /// The place this repository keeps of the tree at `path` set right,
    /// where the `.alt` file there names this repository, or names a
    /// workspace this repository keeps and a repository that is gone.
    fn repair_at(&mut self, path: &Path, said: &mut Said) -> Res<()> {
        let ours = self.our_root()?;
        let Ok(tree) = std::fs::canonicalize(path) else {
            said.failed("not a valid path", path);
            return Ok(());
        };
        if tree == ours {
            return Ok(());
        }
        let marker = tree.join(".alt");
        if marker.is_dir() {
            said.failed("unable to locate repository; .alt is not a file", &marker);
            return Ok(());
        }
        let Ok((root, name)) = parse_workspace_marker(&marker) else {
            said.failed("unable to locate repository; .alt file broken", &marker);
            return Ok(());
        };
        let inferred = Self::keeps_workspace(&ours, &name);
        let names_ours = std::fs::canonicalize(&root).is_ok_and(|root| root == ours);
        // a tree whose repository is gone, or a copy of a tree that still
        // names the repository it was copied from, is this repository's
        // where this one keeps a workspace of its name
        match (Self::keeps_workspace(&root, &name), inferred) {
            (_, true) => {}
            (true, false) if names_ours => {}
            // another repository's tree is set right from that repository
            (true, false) => return Ok(()),
            (false, false) => {
                let why = "unable to locate repository; .alt file does not reference a repository";
                said.failed(why, &marker);
                return Ok(());
            }
        }
        let meta = self
            .store
            .alt_dir
            .join("workspaces")
            .join(&name)
            .join("meta");
        let why = match std::fs::read_to_string(&meta) {
            Err(_) => Some("meta unreadable"),
            Ok(kept) if Path::new(kept.trim()) != tree => Some("meta incorrect"),
            Ok(_) => None,
        };
        if let Some(why) = why {
            said.repaired(why, &meta);
            self.link_workspace(&name, &tree, &ours)?;
        }
        Ok(())
    }

    /// The `.alt` file of each tree this repository keeps set right where
    /// it does not name this repository and the workspace.
    fn repair_trees(&mut self, said: &mut Said) -> Res<()> {
        let ours = self.our_root()?;
        for (name, tree, _) in self.list_workspaces()?.into_iter().skip(1) {
            // a tree that is gone is set right by naming where it went
            if tree.symlink_metadata().is_err() {
                continue;
            }
            if !tree.is_dir() {
                said.failed("not a directory", &tree);
                continue;
            }
            let marker = tree.join(".alt");
            if marker.is_dir() {
                said.failed(".alt is not a file", &tree);
                continue;
            }
            let why = match parse_workspace_marker(&marker) {
                Ok((root, named)) if Self::keeps_workspace(&root, &named) => {
                    let names_ours = std::fs::canonicalize(&root).is_ok_and(|root| root == ours);
                    (!names_ours || named != name).then_some(".alt file incorrect")
                }
                _ => Some(".alt file broken"),
            };
            if let Some(why) = why {
                said.repaired(why, &tree);
                self.link_workspace(&name, &tree, &ours)?;
            }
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
