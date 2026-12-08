//! Directories a checkout leaves empty. One goes, unless it is marked
//! to fold case otherwise than the directory it is in: made again it
//! would take names as that one does, and no longer as it was asked
//! about before anything was written, nor as whoever marked it would
//! have it. Such a one stays, and takes the spelling of what comes to
//! be written in it.

use std::os::unix::fs::MetadataExt;

use super::*;

impl NativeRepo<'_> {
    /// Takes the directory at `dir` away where it is empty and not one
    /// to stay; tells whether it is gone. One that holds something is
    /// an error, and with `for_file`, where a file is to stand at its
    /// name, none stays: nothing is then written in it.
    pub(in crate::native) fn take_empty_dir(
        &self,
        dir: &Path,
        for_file: bool,
    ) -> std::io::Result<bool> {
        // asked for its mark once in a command, and for what it holds
        // only where it is one to stay
        let marks = alt_worktree::control::marked::MARKS;
        if !for_file && marks && self.marked_apart(dir) {
            if std::fs::read_dir(dir)?.next().is_some() {
                return Err(std::io::ErrorKind::DirectoryNotEmpty.into());
            }
            // by the file it is: it may be reached by another spelling
            let found = dir.symlink_metadata()?;
            let mut looked = self.looked.borrow_mut();
            let known = &mut looked.get_or_insert_default().names;
            known.kept.insert((found.dev(), found.ino()));
            return Ok(false);
        }
        std::fs::remove_dir(dir).map(|()| true)
    }

    /// Removes now-empty directories from `dir` up toward the root.
    pub(in crate::native) fn prune_empty_dirs(&self, dir: Option<&Path>) {
        let mut cur = dir;
        while let Some(d) = cur {
            if d == self.root || !matches!(self.take_empty_dir(d, false), Ok(true)) {
                break; // reached the root or a directory that stays
            }
            cur = d.parent();
        }
    }

    /// Removes the directory of a submodule at `abs`, which was empty
    /// when the checkout was planned; one that holds something by now
    /// stays, and is told of.
    pub(super) fn remove_left_empty(&self, abs: &Path, path: &BString) -> Res<()> {
        match self.take_empty_dir(abs, false) {
            Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
                crate::native::checkout_plan::left_in_place(path)
            }
            removed => removed.map(|_| ()).map_err(Into::into),
        }
    }

    /// Removes `path`, where a file is to stand, when it is a directory
    /// with nothing but empty directories inside; a file anywhere in it
    /// is an error.
    pub(super) fn remove_empty_directories(&self, path: &Path) -> Res<()> {
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Ok(());
        }
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                return Err("checkout target is occupied by a directory".into());
            }
            self.remove_empty_directories(&entry.path())?;
        }
        self.take_empty_dir(path, true)?;
        Ok(())
    }

    /// Has each directory above `path` that this command left empty and
    /// in place listed under the spelling `path` has for it: as one
    /// made anew would be. A directory somebody else made is not
    /// touched.
    pub(super) fn respell_kept(&self, path: &[u8]) -> Res<()> {
        let kept = |dir: &Path| {
            let found = dir.symlink_metadata().ok().map(|m| (m.dev(), m.ino()));
            let looked = self.looked.borrow();
            let kept = looked.as_ref().map(|looked| &looked.names.kept);
            found.is_some_and(|found| kept.is_some_and(|kept| kept.contains(&found)))
        };
        if !kept_any(self) {
            return Ok(());
        }
        for at in (0..path.len()).filter(|at| path[*at] == b'/') {
            let wanted = BString::from(path[..at].to_vec());
            let dir = self.abs(&wanted)?;
            let listed = self.as_listed(&wanted, &mut spelled::Listed::default())?;
            let from = self.abs(&listed)?;
            if listed == wanted || !kept(&from) {
                continue;
            }
            // by way of a name of its own, noted first: a directory that
            // folds case keeps the spelling of a name moved onto itself
            let own = self
                .index_path
                .parent()
                .expect("an index is in a directory");
            let way = alt_worktree::control::respelt::Aside::note(own, &dir)?;
            std::fs::rename(&from, way.path())?;
            crash_point!("respelt:aside");
            std::fs::rename(way.path(), &dir).map_err(|e| {
                let (aside, to) = (way.path().display(), dir.display());
                format!("'{aside}', on its way to the name '{to}', cannot be given that name: {e}")
            })?;
        }
        Ok(())
    }

    /// Whether the directory at `dir` is marked otherwise than the one
    /// above it: each directory is asked for its mark once in a command.
    pub(super) fn marked_apart(&self, dir: &Path) -> bool {
        let mut looked = self.looked.borrow_mut();
        let marks = &mut looked.get_or_insert_default().names.marks;
        let mut mark = |dir: &Path| {
            let asked = || alt_worktree::control::marked::mark_of(dir);
            *marks.entry(dir.to_owned()).or_insert_with(asked)
        };
        match (mark(dir), dir.parent()) {
            (Some(own), Some(above)) => mark(above) != Some(own),
            _ => false,
        }
    }
}

/// Whether the command has left any directory empty and in place.
fn kept_any(repo: &NativeRepo<'_>) -> bool {
    let looked = repo.looked.borrow();
    looked.as_ref().is_some_and(|l| !l.names.kept.is_empty())
}
