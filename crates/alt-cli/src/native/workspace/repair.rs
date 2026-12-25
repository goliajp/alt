//! `alt workspace repair [<path>…]`: the links between the repository and
//! the trees of its workspaces set right after either was moved, as `git
//! worktree repair` sets them. The repository keeps the place of each
//! tree in `workspaces/<name>/meta`; each tree names the repository and
//! itself in its `.alt` file.

use super::*;
use crate::prompt::quoted;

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

    /// What there is to do about the tree said last.
    fn next(&mut self, next: &str) {
        self.text += &format!("hint: {next}\n");
    }

    /// What a `.alt` file named before it was written, `None` where there
    /// was none, so that it can be put back by hand.
    fn marked(&mut self, tree: &Path, before: Option<&Path>, now: &Path, name: &str) {
        let named = |root: &Path| format!("'{}', workspace '{name}'", root.display());
        let before = before.map_or("was not there".to_owned(), |root| {
            format!("named {}", named(root))
        });
        self.text += &format!(
            "changed: {} {before}; it names {} now\n",
            tree.join(".alt").display(),
            named(now)
        );
    }

    /// The removal of the workspaces `names`, whose tree is something else
    /// now: a removal refuses it but where `theirs`, the tree of another
    /// repository by that one's own record.
    fn let_go(&mut self, names: &[String], theirs: bool) {
        if names.is_empty() {
            return;
        }
        let each = names
            .iter()
            .map(|name| format!("alt workspace remove {}", quoted(name)));
        let how = match theirs {
            true => "to drop the workspace and leave this tree as it is, run",
            false => {
                "to drop the workspace, run its removal, which refuses this tree and leaves it as it is"
            }
        };
        self.next(&format!("{how}: {}", each.collect::<Vec<_>>().join(" or ")));
    }
}

fn repair_command(tree: &Path) -> String {
    format!("alt workspace repair {}", quoted(&tree.to_string_lossy()))
}

/// How a tree came to be looked at.
#[derive(Clone, Copy)]
enum Asked<'a> {
    /// its path was given
    Named,
    /// the command runs there
    Here,
    /// it is registered for this workspace
    Registered(&'a str),
}

impl NativeRepo<'_> {
    /// Repairs the named trees, or the current tree and this repository's
    /// registered trees when no paths were given.
    pub fn workspace_repair(&mut self, paths: &[PathBuf]) -> Res<()> {
        self.ensure_writable("workspace repair")?;
        let mut said = Said::default();
        let ours = self.our_root()?;
        if paths.is_empty() {
            self.repair_at(Path::new("."), &ours, Asked::Here, &mut said);
            self.repair_trees(&ours, &mut said)?;
        } else {
            for path in paths {
                self.repair_at(path, &ours, Asked::Named, &mut said);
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

    /// Where the store keeps the tree of a workspace to be.
    fn recorded_tree(directory: &Path) -> std::io::Result<PathBuf> {
        let meta = std::fs::read_to_string(directory.join("meta"))?;
        std::fs::canonicalize(meta.trim())
    }

    /// Whether the repository at `root` is not the one at `ours` and keeps
    /// `tree` for its workspace `name`.
    pub(super) fn another_has(root: &Path, ours: &Path, name: &str, tree: &Path) -> bool {
        std::fs::canonicalize(root).is_ok_and(|root| {
            root != ours
                && Self::recorded_tree(&Self::workspace_dir(&root, name))
                    .is_ok_and(|there| there == tree)
        })
    }

    /// The workspaces registered with their tree at `tree`.
    fn registered_at(&self, tree: &Path) -> Res<Vec<String>> {
        let listed = self.list_workspaces()?.into_iter().skip(1);
        let here = listed.filter(|(_, at, _)| std::fs::canonicalize(at).is_ok_and(|at| at == tree));
        Ok(here.map(|(name, ..)| name).collect())
    }

    /// Repairs the tree at `path`; what stops that is said of this tree
    /// alone.
    fn repair_at(&self, path: &Path, ours: &Path, asked: Asked, said: &mut Said) {
        if let Err(error) = self.repair_one(path, ours, asked, said) {
            said.failed(&error.to_string(), path);
        }
    }

    fn repair_one(&self, path: &Path, ours: &Path, asked: Asked, said: &mut Said) -> Res<()> {
        let Ok(tree) = std::fs::canonicalize(path) else {
            said.failed("not a valid path", path);
            return Ok(());
        };
        if tree == ours {
            return Ok(());
        }
        let names = match asked {
            Asked::Registered(name) => vec![name.to_owned()],
            _ => self.registered_at(&tree)?,
        };
        let marker = tree.join(".alt");
        match marker.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                said.failed("unable to locate repository; .alt is not a file", &marker);
                said.let_go(&names, false);
                return Ok(());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return self.repair_unmarked(&tree, ours, asked, &names, said);
            }
            Err(error) => return Err(error.into()),
        }
        let read = parse_workspace_marker(&marker).ok();
        let Some((root, name)) = read.filter(|(_, name)| check_workspace_name(name).is_ok()) else {
            said.failed("unable to locate repository; .alt file broken", &marker);
            if tree.join(".git").symlink_metadata().is_ok() {
                said.let_go(&names, false);
            } else if !names.is_empty() {
                let again = repair_command(&tree);
                said.next(&format!("move that file away, then run: {again}"));
            }
            return Ok(());
        };
        if matches!(asked, Asked::Registered(kept) if kept != name) {
            said.failed(".alt file names a different workspace", &marker);
            said.let_go(&names, Self::another_has(&root, ours, &name, &tree));
            return Ok(());
        }
        let directory = Self::workspace_dir(ours, &name);
        if !directory.is_dir() || Self::owned_elsewhere(&root, ours, &name, &tree, &directory)? {
            said.failed(".alt file does not belong to this workspace", &marker);
            let theirs = Self::workspace_dir(&root, &name);
            // a removal keeps a workspace whose name the tree bears where
            // the other repository does not say that the tree is its own
            let proven = Self::another_has(&root, ours, &name, &tree);
            if !names.is_empty() && (proven || !names.contains(&name)) {
                said.let_go(&names, proven);
            } else if theirs.is_dir() {
                let root = quoted(&root.to_string_lossy());
                let tree = quoted(&tree.to_string_lossy());
                said.next(&format!(
                    "repair it from its own repository: alt -C {root} workspace repair {tree}"
                ));
            }
            return Ok(());
        }
        if let Some((why, held)) = Self::held_elsewhere(ours, &name, &tree, &directory)? {
            said.failed(why, &held);
            said.next(&format!(
                "to link {} in its place, move {} away, then run: {}",
                quoted(&tree.to_string_lossy()),
                quoted(&held.to_string_lossy()),
                repair_command(&tree)
            ));
            return Ok(());
        }
        let meta = directory.join("meta");
        let (why, wrong) = match std::fs::read_to_string(&meta) {
            Err(_) => ("meta unreadable", &meta),
            Ok(kept) if Path::new(kept.trim()) != tree => ("meta incorrect", &meta),
            Ok(_) if root != ours => (".alt file broken", &tree),
            Ok(_) => return Ok(()),
        };
        self.link_workspace(&name, &tree, ours)?;
        said.repaired(why, wrong);
        if root != ours {
            said.marked(&tree, Some(&root), ours, &name);
        }
        Ok(())
    }

    /// The tree at `tree` has no `.alt`: it is made again only where the
    /// path was given and one workspace, of the `names`, is registered
    /// there, as what is there may be no tree of this repository now.
    fn repair_unmarked(
        &self,
        tree: &Path,
        ours: &Path,
        asked: Asked,
        names: &[String],
        said: &mut Said,
    ) -> Res<()> {
        let git = tree.join(".git");
        if !names.is_empty() && git.symlink_metadata().is_ok() {
            said.failed("a git repository is in the tree", &git);
            said.let_go(names, false);
            return Ok(());
        }
        match names {
            [name] if matches!(asked, Asked::Named) => {
                self.link_workspace(name, tree, ours)?;
                said.repaired(".alt file broken", tree);
                said.marked(tree, None, ours, name);
            }
            [_, _, ..] => {
                said.failed("more than one workspace is registered here", tree);
                said.let_go(names, false);
            }
            _ => {
                let why = "unable to locate repository; .alt file broken";
                said.failed(why, &tree.join(".alt"));
                if !names.is_empty() {
                    let again = repair_command(tree);
                    said.next(&format!("to make the file again, run: {again}"));
                }
            }
        }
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

    /// Why the workspace `name` cannot be linked to `tree`, and the `.alt`
    /// file that stands against it: the one of the tree it is registered
    /// at, which names it still or does not read.
    fn held_elsewhere(
        ours: &Path,
        name: &str,
        tree: &Path,
        directory: &Path,
    ) -> Res<Option<(&'static str, PathBuf)>> {
        let registered = match Self::recorded_tree(directory) {
            Ok(registered) => registered,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if registered == tree {
            return Ok(None);
        }
        let marker = registered.join(".alt");
        match marker.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let Ok((root, linked)) = parse_workspace_marker(&marker) else {
            let why = "unreadable .alt file in the tree the workspace is registered at";
            return Ok(Some((why, marker)));
        };
        let held =
            linked == name && !Self::owned_elsewhere(&root, ours, name, &registered, directory)?;
        Ok(held.then_some(("workspace is still linked to its registered tree", marker)))
    }

    fn repair_trees(&self, ours: &Path, said: &mut Said) -> Res<()> {
        for (name, tree, _) in self.list_workspaces()?.into_iter().skip(1) {
            // a tree that is gone is set right by naming where it went
            if tree.symlink_metadata().is_err() {
                continue;
            }
            if !tree.is_dir() {
                said.failed("not a directory", &tree);
                said.let_go(&[name], false);
                continue;
            }
            self.repair_at(&tree, ours, Asked::Registered(&name), said);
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
