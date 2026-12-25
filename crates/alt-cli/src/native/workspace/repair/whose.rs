//! Whose a tree is, by what it names and what each repository keeps.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use super::super::parse_workspace_marker;
use crate::native::{NativeRepo, Res};

/// Whether `error` says that nothing is at a path: a file above it is as
/// good as nothing there.
fn absent(error: &Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

impl NativeRepo<'_> {
    pub(super) fn workspace_dir(root: &Path, name: &str) -> PathBuf {
        root.join(".alt").join("workspaces").join(name)
    }

    /// Where the store keeps the tree of a workspace to be.
    fn recorded_tree(directory: &Path) -> std::io::Result<PathBuf> {
        let meta = std::fs::read_to_string(directory.join("meta"))?;
        std::fs::canonicalize(meta.trim())
    }

    /// Whether the repository at `root` is not the one at `ours` and keeps
    /// `tree` for its workspace `name`.
    pub(in crate::native::workspace) fn another_has(
        root: &Path,
        ours: &Path,
        name: &str,
        tree: &Path,
    ) -> bool {
        std::fs::canonicalize(root).is_ok_and(|root| {
            root != ours
                && Self::recorded_tree(&Self::workspace_dir(&root, name))
                    .is_ok_and(|there| there == tree)
        })
    }

    /// Whether the repository at `root` has its workspace `name` whole at
    /// another tree than `tree`: one it keeps, which names both.
    fn has_its_own(root: &Path, name: &str, tree: &Path) -> bool {
        Self::recorded_tree(&Self::workspace_dir(root, name)).is_ok_and(|there| {
            there != tree
                && parse_workspace_marker(&there.join(".alt")).is_ok_and(|(back, named)| {
                    named == name && std::fs::canonicalize(back).is_ok_and(|back| back == root)
                })
        })
    }

    /// Whether `tree`, which names the repository at `root` and the
    /// workspace `name`, may be that repository's and not that of the one
    /// at `ours`, which keeps `directory` for a workspace of that name.
    pub(super) fn owned_elsewhere(
        root: &Path,
        ours: &Path,
        name: &str,
        tree: &Path,
        directory: &Path,
    ) -> Res<bool> {
        let root = match std::fs::canonicalize(root) {
            Ok(root) if root == ours => return Ok(false),
            Ok(root) => root,
            Err(error) if absent(&error) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        match Self::workspace_dir(&root, name).symlink_metadata() {
            // the repository was moved and another made where it was, which
            // has a workspace of that name too: the tree is not that one's
            // only where that one has its own
            Ok(_) => Ok(
                !(Self::recorded_tree(directory).is_ok_and(|here| here == tree)
                    && Self::has_its_own(&root, name, tree)),
            ),
            Err(error) if absent(&error) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// Why the workspace `name` cannot be linked to `tree`, and the `.alt`
    /// file that stands against it: the one of the tree it is registered
    /// at, which names it still or does not read.
    pub(super) fn held_elsewhere(
        ours: &Path,
        name: &str,
        tree: &Path,
        directory: &Path,
    ) -> Res<Option<(&'static str, PathBuf)>> {
        let registered = match Self::recorded_tree(directory) {
            Ok(registered) => registered,
            Err(error) if absent(&error) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if registered == tree {
            return Ok(None);
        }
        let marker = registered.join(".alt");
        match marker.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Ok(None),
            Err(error) if absent(&error) => return Ok(None),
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
}
