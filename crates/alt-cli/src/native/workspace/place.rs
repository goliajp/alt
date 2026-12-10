//! Where the tree of a new workspace goes. Nothing is made there before
//! the workspace is found free to be made: a workspace that is refused
//! leaves no directory behind.

use super::super::*;
use super::refused;

/// `path` with every link above it followed, though it need not be
/// there: the nearest directory that is, as the system names it, and
/// what of the path lies beneath that.
pub(super) fn resolved(path: &Path) -> Res<PathBuf> {
    let path = std::path::absolute(path)?;
    let mut beneath = Vec::new();
    let mut at = path.as_path();
    loop {
        match std::fs::canonicalize(at) {
            Ok(there) => return Ok(beneath.iter().rev().fold(there, |at, name| at.join(name))),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            Err(e) => match (at.parent(), at.file_name()) {
                (Some(above), Some(name)) => {
                    beneath.push(name.to_owned());
                    at = above;
                }
                _ => return Err(e.into()),
            },
        }
    }
}

impl NativeRepo<'_> {
    /// Where the tree of the new workspace `name` goes, the root of the
    /// store, and where the store keeps what is the workspace's:
    /// refused where the tree or that cannot be made there. Nothing is
    /// made.
    pub(super) fn workspace_place(
        &self,
        name: &str,
        worktree: &Path,
    ) -> Res<(PathBuf, PathBuf, PathBuf)> {
        // what a workspace cut short as it was made left where it asked
        checkout_files::clear_left(&self.store.alt_dir)?;
        // the working tree must live outside the repository: a tree nested
        // under another workspace's would show up there as untracked files.
        let abs = resolved(worktree)?;
        // as git: a tree goes only where nothing is, or an empty directory;
        // so never over the repository or a directory above it
        let empty = || std::fs::read_dir(&abs).map(|mut names| names.next().is_none());
        if abs.symlink_metadata().is_ok() && !empty().unwrap_or(false) {
            let said = format!("'{}' already exists", worktree.display());
            return Err(settings::fatal(said));
        }
        let repo_root =
            std::fs::canonicalize(self.store.alt_dir.parent().unwrap_or(&self.store.alt_dir))?;
        if abs.starts_with(&repo_root) {
            let why = "workspace working tree must be outside the repository";
            return Err(refused(why.to_owned()));
        }
        let ws_dir = self.store.alt_dir.join("workspaces").join(name);
        if ws_dir.exists() {
            let why =
                "workspace registry already exists; inspect incomplete creation before retrying";
            return Err(refused(why.to_owned()));
        }
        Ok((abs, repo_root, ws_dir))
    }

    /// Makes the directory of the tree of the workspace `new`, and
    /// refuses a tree `target` that cannot come there: the directories
    /// made for it are then taken away again, as they are where one of
    /// them cannot be made.
    pub(super) fn make_tree_for(&mut self, new: Coord, target: &[WorkEntry]) -> Res<()> {
        let mut made = Vec::new();
        let mut at = Some(new.root.as_path());
        while let Some(dir) = at.filter(|dir| dir.symlink_metadata().is_err()) {
            made.push(dir.to_owned());
            at = dir.parent();
        }
        let mut can_come = Ok(());
        for dir in made.iter().rev() {
            can_come = can_come.and_then(|()| Ok(std::fs::create_dir(dir)?));
        }
        if can_come.is_ok() {
            let (id, request) = (self.id.clone(), self.request_id);
            let tree = NativeRepo::attach(&mut *self.store, new, id, request);
            can_come = tree.ensure_tree_can_come(target);
        }
        if can_come.is_err() {
            for dir in &made {
                let _ = std::fs::remove_dir(dir);
            }
        }
        can_come
    }
}
