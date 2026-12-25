//! `alt workspace repair [<path>…]`: the links between the repository and
//! the trees of its workspaces set right after either was moved, as `git
//! worktree repair` sets them. The repository keeps the place of each
//! tree in `workspaces/<name>/meta`; each tree names the repository and
//! itself in its `.alt` file.

use super::rules::marker_of;
use super::*;
use crate::prompt::quoted;
use said::{Said, repair_command};

mod said;
mod whose;

const CHANGED: &str = "the .alt file was changed while the tree was looked at";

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
        said.end()
    }

    /// The root of this repository, in full.
    fn our_root(&self) -> Res<PathBuf> {
        let alt_dir = &self.store.alt_dir;
        Ok(std::fs::canonicalize(alt_dir.parent().unwrap_or(alt_dir))?)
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
        let read = std::fs::read_to_string(&marker).unwrap_or_default();
        let named = marker_of(&read).filter(|(_, name)| check_workspace_name(name).is_ok());
        let Some((root, name)) = named else {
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
            let proven = Self::another_has(&root, ours, &name, &tree);
            // a removal keeps a workspace whose name the tree bears where
            // the other repository does not say that the tree is its own
            if !names.is_empty() && (proven || !names.contains(&name)) {
                said.let_go(&names, proven);
            } else if proven || !directory.is_dir() && Self::workspace_dir(&root, &name).is_dir() {
                let root = quoted(&root.to_string_lossy());
                let tree = quoted(&tree.to_string_lossy());
                said.next(&format!(
                    "repair it from its own repository: alt -C {root} workspace repair {tree}"
                ));
            } else if directory.is_dir() {
                said.next(&format!(
                    "it cannot be told whose tree this is; where it is this repository's, move the repository at {} away, then run: {}",
                    quoted(&root.to_string_lossy()),
                    repair_command(&tree)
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
        let same =
            |path: &Path, place: &Path| std::fs::canonicalize(path).is_ok_and(|p| p == place);
        let meta = directory.join("meta");
        let kept = match std::fs::read_to_string(&meta) {
            Err(_) => Some("meta unreadable"),
            Ok(kept) => (!same(Path::new(kept.trim()), &tree)).then_some("meta incorrect"),
        };
        let moved = !same(&root, ours);
        if kept.is_none() && !moved {
            return Ok(());
        }
        let link = Link {
            meta: kept.is_some().then_some(meta.as_path()),
            marker: &marker,
            read: &read,
            root: moved.then_some(ours),
        };
        if !said.after(link.write(&name, &tree))? {
            said.failed(CHANGED, &marker);
            said.next(&format!("run it again: {}", repair_command(&tree)));
            return Ok(());
        }
        match kept {
            Some(why) => said.repaired(why, &meta),
            None => said.repaired(".alt file broken", &tree),
        }
        if moved {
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
                let marker = tree.join(".alt");
                let named = marker_bytes(ours, name)?;
                let made = crate::durable::write_new(&marker, named.as_bytes());
                if said.after(made.map_err(Into::into))? {
                    said.repaired(".alt file broken", tree);
                    said.marked(tree, None, ours, name);
                } else {
                    said.failed(CHANGED, &marker);
                    said.next(&format!("run it again: {}", repair_command(tree)));
                }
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
}

/// What a `.alt` file names: the repository at `root` and the workspace.
fn marker_bytes(root: &Path, name: &str) -> Res<String> {
    let root = root.to_str().ok_or("non-utf8 repo path")?;
    Ok(format!("{root}\n{name}\n"))
}

/// What is written to link a tree and its workspace again, each only where
/// it is wrong.
struct Link<'a> {
    /// the file the repository keeps the place of the tree in
    meta: Option<&'a Path>,
    /// the `.alt` file of the tree, and what was read of it
    marker: &'a Path,
    read: &'a str,
    /// the repository it is to name
    root: Option<&'a Path>,
}

impl Link<'_> {
    /// Links the workspace `name` and `tree`; `false`, and nothing written,
    /// where the `.alt` file is not what was read any more.
    fn write(&self, name: &str, tree: &Path) -> Res<bool> {
        if !std::fs::read_to_string(self.marker).is_ok_and(|now| now == self.read) {
            return Ok(false);
        }
        if let Some(meta) = self.meta {
            crate::durable::write(meta, tree.to_str().ok_or("non-utf8 worktree path")?)?;
        }
        if let Some(root) = self.root {
            crate::durable::write(self.marker, marker_bytes(root, name)?)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_changed_since_it_was_read_is_left_with_the_meta() {
        let dir = alt_os::temp::tempdir().unwrap();
        let (meta, marker) = (dir.path().join("meta"), dir.path().join(".alt"));
        std::fs::write(&meta, "/before").unwrap();
        std::fs::write(&marker, "/theirs\nwt\n").unwrap();
        let link = |read| Link {
            meta: Some(&meta),
            marker: &marker,
            read,
            root: Some(Path::new("/ours")),
        };
        let tree = Path::new("/tree");
        assert!(!link("/old\nwt\n").write("wt", tree).unwrap());
        assert_eq!(std::fs::read_to_string(&meta).unwrap(), "/before");
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "/theirs\nwt\n");
        assert!(link("/theirs\nwt\n").write("wt", tree).unwrap());
        assert_eq!(std::fs::read_to_string(&meta).unwrap(), "/tree");
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "/ours\nwt\n");
    }

    #[test]
    fn a_marker_that_came_meanwhile_is_not_written_over() {
        let dir = alt_os::temp::tempdir().unwrap();
        let marker = dir.path().join(".alt");
        std::fs::write(&marker, "/theirs\nwt\n").unwrap();
        assert!(!crate::durable::write_new(&marker, b"/ours\nwt\n").unwrap());
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "/theirs\nwt\n");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        std::fs::remove_file(&marker).unwrap();
        assert!(crate::durable::write_new(&marker, b"/ours\nwt\n").unwrap());
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "/ours\nwt\n");
    }
}
