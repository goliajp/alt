//! What a checkout reads from and writes to the working tree, one path at a
//! time, and the checks that run before the first write.

use super::checkout_plan::holds_untracked;
use super::checkout_recovery::{CheckoutIntent, EMPTY_DIRECTORY, FileChange, FileState};
use super::*;
use recovery::hash;

pub(super) mod apart;
mod asked;
mod asking;
mod clash;
mod directories;
mod folded;
mod kind;
mod left_out;
mod modes;
mod moves;
mod names;
mod near;
mod paths;
#[cfg(debug_assertions)]
mod racing;
mod shared;
mod spelled;

pub(super) use asked::clear_left;
pub(super) use asking::Known;
pub(super) use folded::left_as_one_file;
pub(super) use paths::{ensure_no_control_directory, names_control_directory};
pub(super) use shared::Whose;
pub(super) use spelled::Listed;

impl NativeRepo<'_> {
    pub(super) fn file_state(&self, path: &BString, persist: bool) -> Res<Option<FileState>> {
        use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
        let abs = self.abs(path)?;
        match abs.symlink_metadata() {
            Ok(meta) if meta.file_type().is_symlink() => {
                let bytes = std::fs::read_link(abs)?;
                Ok(Some(FileState {
                    mode: 0o120000,
                    contents: if persist {
                        self.snapshot(bytes.as_os_str().as_bytes())?
                    } else {
                        hash(bytes.as_os_str().as_bytes())
                    },
                }))
            }
            Ok(meta) if meta.is_file() => {
                let mode = if meta.permissions().mode() & 0o111 != 0 {
                    0o100755
                } else {
                    0o100644
                };
                Ok(Some(FileState {
                    mode,
                    contents: {
                        let bytes = std::fs::read(abs)?;
                        if persist {
                            self.snapshot(&bytes)?
                        } else {
                            hash(&bytes)
                        }
                    },
                }))
            }
            Ok(meta) if meta.is_dir() => Ok(Some(FileState {
                mode: 0o160000,
                contents: String::new(),
            })),
            Ok(_) => Err("checkout encountered unsupported special file".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// What a checkout that manages the `owned` paths finds at `path`.
    /// Nothing lives beneath an owned file or symlink. A directory is a
    /// submodule placeholder where `gitlink` expects one; anywhere else it
    /// only holds other paths and is not content itself.
    pub(super) fn observed(
        &self,
        path: &BString,
        persist: bool,
        gitlink: bool,
        owned: &dyn Fn(&[u8]) -> bool,
    ) -> Res<Option<FileState>> {
        if self.validate_path_among(path, owned)? {
            return Ok(None);
        }
        Ok(self
            .file_state(path, persist)?
            .filter(|state| state.mode != 0o160000 || gitlink))
    }

    /// [`observed`](Self::observed) for one recorded change among `paths`,
    /// the paths of every change of the same checkout.
    pub(super) fn observed_among(
        &self,
        paths: &std::collections::HashSet<&[u8]>,
        change: &FileChange,
    ) -> Res<Option<FileState>> {
        let states = || [&change.before, &change.after].into_iter().flatten();
        let path = BString::from(change.path.clone());
        if states().any(|state| state.mode == EMPTY_DIRECTORY) {
            return self.observed_directory(&path, false, &|p| paths.contains(p));
        }
        let gitlink = states().any(|state| state.mode == 0o160000);
        self.observed(&path, false, gitlink, &|p| paths.contains(p))
    }

    /// Applies recorded changes. What leaves goes first: a path can only
    /// turn from a file or a symlink into a directory, or back, once the
    /// old side is out of the way. A file that only moves is renamed
    /// then, and what could not be renamed leaves, as does what is
    /// reached under another spelling, and is written with the rest.
    pub(super) fn apply_changes<'c>(
        &self,
        changes: impl Iterator<Item = &'c FileChange> + Clone,
        modes: &modes::Modes,
        had: &dyn Fn(&[u8]) -> bool,
    ) -> Res<()> {
        let removed = |c: &&FileChange| c.after.is_none();
        let apply = |change: &FileChange| -> Res<()> {
            crash_point!("checkout-file:before");
            let path = BString::from(change.path.clone());
            let applied = self.apply_file_state(&path, &change.after, modes);
            #[cfg(debug_assertions)]
            let applied =
                applied.and_then(|()| self.changed_in_its_tick(&path, &change.after, modes));
            applied.map_err(|e| format!("cannot write '{path}': {e}").into())
        };
        let all: Vec<&FileChange> = changes.collect();
        // what was found in the way of this checkout is not there after it
        let mut looked = self.looked.borrow_mut();
        let known = looked.take().map(|looked| looked.names.after_writing());
        *looked = known.map(checkout_plan::Looked::of_names);
        drop(looked);
        // a change made for another command, or taken back, was not asked about
        self.ask_near(all.iter().map(|c| c.path.as_slice()), std::iter::empty())?;
        let moves = self.moves_among(&all)?;
        let stays = |c: &&FileChange| !moves.contains_key(c.path.as_slice());
        let leaving = all.iter().copied().filter(removed);
        leaving.filter(stays).try_for_each(apply)?;
        let moved = self.rename_moved(&all, &moves)?;
        let rest = || {
            all.iter()
                .copied()
                .filter(|c| !moved.contains(c.path.as_slice()))
        };
        rest()
            .filter(removed)
            .filter(|c| !stays(c))
            .try_for_each(apply)?;
        self.clear_respelled(rest().filter(|c| !removed(c)), had)?;
        rest().filter(|c| !removed(c)).try_for_each(apply)
    }

    /// Refuses, before anything is written, a change that would put a file
    /// where a directory still holds something the changes do not remove.
    pub(super) fn ensure_directories_replaceable(&self, intent: &CheckoutIntent) -> Res<()> {
        let removed: std::collections::HashSet<&[u8]> = intent
            .files
            .iter()
            .filter(|c| c.after.is_none())
            .map(|c| c.path.as_slice())
            .collect();
        for change in &intent.files {
            let file = |s: &FileState| s.mode != 0o160000 && s.mode != EMPTY_DIRECTORY;
            if change.after.as_ref().is_some_and(file) {
                self.ensure_replaceable(&BString::from(change.path.clone()), &|p| {
                    removed.contains(p)
                })?;
            }
        }
        Ok(())
    }

    /// A directory at `path` may give way to a file only when every file in
    /// it is one the checkout `removes`.
    fn ensure_replaceable(&self, path: &BString, removes: &dyn Fn(&[u8]) -> bool) -> Res<()> {
        match self.files_beneath(path)?.iter().all(|f| removes(f)) {
            true => Ok(()),
            false => Err(holds_untracked(path)),
        }
    }

    fn apply_file_state(
        &self,
        path: &BString,
        state: &Option<FileState>,
        modes: &modes::Modes,
    ) -> Res<()> {
        super::tree_state::wrote_file(&self.root);
        let abs = self.abs(path)?;
        match state {
            None => {
                self.beneath_directories(path)?;
                match abs.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                    true => super::checkout_plan::remove_left_empty(&abs, path)?,
                    false => crate::durable::remove_file(&abs)?,
                }
                directories::sync_parent(&abs)?;
                self.prune_empty_dirs(abs.parent());
            }
            Some(state) if state.mode == 0o160000 => {
                self.make_directories_above(path)?;
                match abs.symlink_metadata() {
                    Ok(found) if found.is_dir() => {}
                    Ok(_) => {
                        crate::durable::remove_file(&abs)?;
                        std::fs::create_dir(&abs)?;
                    }
                    Err(_) => std::fs::create_dir(&abs)?,
                }
                std::fs::File::open(&abs)?.sync_all()?;
                directories::sync_parent(&abs)?;
            }
            Some(state) if state.mode == EMPTY_DIRECTORY => self.put_directory(path, &abs)?,
            Some(state) => self.put_file(path, &abs, state, modes)?,
        }
        self.sync_parents(&abs)
    }

    /// Puts the file or the symlink `state` at `path`, written beside it
    /// and renamed into place, a file with the permissions `modes` keeps
    /// for it where they do.
    fn put_file(
        &self,
        path: &BString,
        abs: &Path,
        state: &FileState,
        modes: &modes::Modes,
    ) -> Res<()> {
        let bytes = self.read_snapshot(&state.contents)?;
        let parent = abs.parent().ok_or("checkout path has no parent")?;
        self.make_directories_above(path)?;
        paths::remove_empty_directories(abs)?;
        if state.mode == 0o120000 {
            let temp = alt_os::temp::tempdir_in(parent)?;
            let link = temp.path().join("link");
            symlink_to(&bytes, &link)?;
            let made = alt_worktree::FileStat::of(&link.symlink_metadata()?);
            #[cfg(debug_assertions)]
            crate::crash::tick_past("named", &self.index_path, made.mtime);
            crate::durable::rename(link, abs)?;
            self.note_written(path, abs, state, &made)?;
            std::fs::File::open(parent)?.sync_all()?;
        } else {
            use std::os::unix::fs::PermissionsExt;
            let mut tmp = alt_os::temp::NamedTempFile::new_in(parent)?;
            tmp.write_all(&bytes)?;
            let kept = modes.get(&(path.to_vec(), state.contents.clone()));
            let mode = kept.copied().unwrap_or(modes::plain(state.mode));
            tmp.as_file()
                .set_permissions(std::fs::Permissions::from_mode(mode))?;
            tmp.as_file().sync_all()?;
            let made = alt_worktree::FileStat::of(&tmp.as_file().metadata()?);
            #[cfg(debug_assertions)]
            crate::crash::tick_past("named", &self.index_path, made.mtime);
            tmp.persist(abs)?;
            self.note_written(path, abs, state, &made)?;
            std::fs::File::open(parent)?.sync_all()?;
        }
        Ok(())
    }

    /// Remembers what a file looks like right after the checkout wrote it,
    /// for the snapshot of the index the checkout ends with. Only a file
    /// written as the checkout planned from a tree's entries counts: an
    /// undo or a recovery writes back what it once found there, which
    /// need not be what the index holds. Nor does a file count whose
    /// stat would not show a change made to it since it was written,
    /// when its stat was `made`.
    fn note_written(
        &self,
        path: &BString,
        abs: &Path,
        state: &FileState,
        made: &alt_worktree::FileStat,
    ) -> Res<()> {
        let planned = self.planned.borrow();
        let as_planned = planned.as_ref().and_then(|p| p.files.get(path.as_slice()));
        if as_planned.is_some_and(|f| f.mode == state.mode && f.contents == state.contents) {
            let stat = alt_worktree::FileStat::of(&std::fs::symlink_metadata(abs)?);
            if stat.shows_changes_since(made) {
                self.written.borrow_mut().push((path.clone(), stat));
            }
        }
        Ok(())
    }
}
