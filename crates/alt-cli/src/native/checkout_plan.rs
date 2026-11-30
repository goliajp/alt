//! What a checkout will do, worked out before anything is written: the
//! checks that can refuse it, and the list of paths it changes.

use super::checkout_files::apart::{Coming, respell};
use super::checkout_recovery::{CheckoutIntent, FileChange};
use super::*;
use recovery::canonical_index;

mod in_the_way;
mod standing;

pub(super) use in_the_way::Looked;
pub(super) use standing::Standing;

/// The paths whose content and mode are the same in both trees. A checkout
/// leaves them alone, whatever the working tree holds there.
fn unchanged<'a>(
    old: &'a [WorkEntry],
    target: &'a [WorkEntry],
) -> std::collections::HashSet<&'a [u8]> {
    let before: std::collections::HashMap<&[u8], &WorkEntry> =
        old.iter().map(|e| (e.path.as_slice(), e)).collect();
    target
        .iter()
        .filter(|t| {
            before
                .get(t.path.as_slice())
                .is_some_and(|o| o.oid == t.oid && o.mode == t.mode)
        })
        .map(|t| t.path.as_slice())
        .collect()
}

fn by_path(entries: &[WorkEntry]) -> std::collections::HashSet<&BString> {
    entries.iter().map(|e| &e.path).collect()
}

impl NativeRepo<'_> {
    /// Ends the list of what a checkout changes: a file that a path
    /// which comes reaches by another spelling is not removed, and the
    /// ignored files in a directory that becomes a file are removed with
    /// it, recorded so that an undo brings them back.
    fn settle_changes<'p>(
        &self,
        files: &mut Vec<FileChange>,
        come: impl Iterator<Item = &'p BString>,
        ignored: Vec<BString>,
    ) -> Res<()> {
        self.keep_respelled(files, come)?;
        for path in ignored {
            files.push(FileChange {
                before: self.file_state(&path, true)?,
                path: path.to_vec(),
                after: None,
            });
        }
        Ok(())
    }

    /// What refuses a checkout before anything is written.
    pub(super) fn preflight_checkout(&self, old: &[WorkEntry], target: &[WorkEntry]) -> Res<()> {
        self.preflight_paths(old, target)?;
        let coming = Coming::of(old, target, &unchanged(old, target));
        self.ensure_new_apart(&coming)
    }

    /// The checks of [`preflight_checkout`](Self::preflight_checkout) but
    /// the one that the paths which come are apart from each other, which
    /// an import has settled by leaving paths out.
    pub(super) fn preflight_paths(&self, old: &[WorkEntry], target: &[WorkEntry]) -> Res<()> {
        let old_paths: std::collections::HashSet<&[u8]> =
            old.iter().map(|e| e.path.as_slice()).collect();
        let same = unchanged(old, target);
        let coming = Coming::of(old, target, &same);
        let respelled = self.respelled_by(&coming)?;
        let tracked = |p: &[u8]| old_paths.contains(p) || respelled.contains_key(p);
        let changed = old.iter().filter(|e| !same.contains(e.path.as_slice()));
        let had = |path: &&BString| old_paths.contains(path.as_slice());
        let stay = target.iter().map(|e| &e.path).filter(had);
        self.ensure_none_shared(changed.map(|e| &e.path), stay.clone())?;
        self.ensure_none_unseen(target.iter().map(|e| &e.path).filter(|p| !had(p)), stay)?;
        let standing = self.standing_of(old, target, &tracked)?;
        if let Some(file) = standing.stops() {
            let tracked = old.iter().map(|e| &e.path);
            let why = self.why_in_the_way(file, tracked)?;
            return Err(crate::machine::Failure::refusal("precondition_failed", why).into());
        }
        if let Some(directory) = standing.directories.first() {
            return Err(holds_untracked(directory));
        }
        // an ignored file where a directory is needed gives way
        let tracked = |p: &[u8]| tracked(p) || standing.gives_way(p);
        let mut rules = self.rules();
        for entry in old.iter().filter(|e| !same.contains(e.path.as_slice())) {
            self.validate_path_among(&entry.path, &tracked)?;
        }
        for entry in target.iter().filter(|e| !same.contains(e.path.as_slice())) {
            let beneath_tracked = self.validate_path_among(&entry.path, &tracked)?;
            self.ensure_path_allowed(&entry.path)?;
            let on_disk = match beneath_tracked {
                true => None,
                false => self.abs(&entry.path)?.symlink_metadata().ok(),
            };
            match on_disk {
                Some(m) if m.is_dir() && entry.mode != 0o160000 => {
                    self.ignored_in_the_way(&entry.path, &tracked, &mut rules)?;
                }
                _ => {}
            }
            if entry.mode != 0o160000 && self.store.odb.get(&entry.oid)?.is_none() {
                return Err("missing checkout object".into());
            }
        }
        for entry in old.iter().filter(|e| !same.contains(e.path.as_slice())) {
            self.ensure_path_allowed(&entry.path)?;
        }
        Ok(())
    }

    /// How a scan stores the files once a checkout has made its changes,
    /// each a path and the entry that comes there, none where the path
    /// leaves.
    fn checkout_rescan<'e>(
        &self,
        changes: impl Iterator<Item = (&'e BString, Option<&'e WorkEntry>)>,
    ) -> Res<tree_state::Rescan> {
        let mut coming = Vec::new();
        for (path, entry) in changes {
            if let Some(dir) = tree_state::attributes_dir(path) {
                let content = entry.map(|entry| self.attributes_of(entry));
                coming.push((dir.to_vec(), content.transpose()?.flatten()));
            }
        }
        self.rescan(&coming, true)
    }

    pub(super) fn prepare_checkout(
        &self,
        old: &[WorkEntry],
        target: &[WorkEntry],
    ) -> Res<CheckoutIntent> {
        let targets: std::collections::BTreeMap<_, _> =
            target.iter().map(|t| (&t.path, t)).collect();
        let old_paths: std::collections::HashSet<&[u8]> =
            old.iter().map(|e| e.path.as_slice()).collect();
        let same = unchanged(old, target);
        let respelled = self.respelled_by(&Coming::of(old, target, &same))?;
        let tracked = |p: &[u8]| old_paths.contains(p) || respelled.contains_key(p);
        let mut rules = self.rules();
        // an ignored file where a directory is needed goes as a tracked
        // file that leaves does
        let standing = self.standing_of(old, target, &tracked)?;
        let tracked = |p: &[u8]| tracked(p) || standing.gives_way(p);
        let changed = old.iter().chain(target).map(|e| &e.path);
        let changed = changed.filter(|p| !same.contains(p.as_slice()));
        let paths: std::collections::BTreeSet<_> = changed.chain(&standing.given_way).collect();
        let gitlinks: std::collections::HashSet<&BString> = old
            .iter()
            .chain(target)
            .filter(|e| e.mode == 0o160000)
            .map(|e| &e.path)
            .collect();
        let attrs = self.converter_for(target)?;
        let rescan = self.checkout_rescan(paths.iter().map(|p| (*p, targets.get(p).copied())))?;
        // paths found as a file or symlink: the preflight has made sure
        // nothing but a tracked path stands above another as a non-directory
        let mut files_on_disk: std::collections::HashSet<&[u8]> = std::collections::HashSet::new();
        let mut ignored = Vec::new();
        let mut files = Vec::new();
        let mut planned = std::collections::HashMap::new();
        let mut listed = super::checkout_files::Listed::default();
        for path in paths {
            let file =
                |above: &[u8]| files_on_disk.contains(above) || respelled.contains_key(above);
            let mut parents = path.iter().enumerate().filter(|(_, b)| **b == b'/');
            let beneath_file = parents.any(|(at, _)| file(&path.as_slice()[..at]));
            let found = match beneath_file {
                true => None,
                false => self.file_state(path, true)?,
            };
            let directory = found.as_ref().is_some_and(|s| s.mode == 0o160000);
            let before = found.filter(|_| !directory || gitlinks.contains(path));
            if before.is_some() && !gitlinks.contains(path) {
                files_on_disk.insert(path.as_slice());
            }
            let after = targets
                .get(path)
                .map(|t| self.target_state(t, &attrs, &rescan));
            let after = after.transpose()?.map(|(state, file)| {
                planned.extend(file.map(|file| (path.to_vec(), file)));
                state
            });
            // the directory of a submodule goes with its entry while it is
            // empty; what it holds is not this checkout's to remove
            if before.as_ref().is_some_and(|s| s.mode == 0o160000)
                && after.is_none()
                && std::fs::read_dir(self.abs(path)?)?.next().is_some()
            {
                left_in_place(path)?;
                continue;
            }
            if directory && after.as_ref().is_some_and(|s| s.mode != 0o160000) {
                ignored.extend(self.ignored_in_the_way(path, &tracked, &mut rules)?);
            }
            // a file that stays as it is under another spelling of its
            // name, or of a directory above it, is written again
            let plain = after.as_ref().is_some_and(|s| s.mode != 0o160000);
            if before != after || (plain && self.spelled_otherwise(path, &mut listed)?) {
                files.push(FileChange {
                    path: path.to_vec(),
                    before,
                    after,
                });
            }
        }
        respell(&mut files, &respelled);
        let come = target.iter().map(|e| &e.path);
        let come = come.filter(|p| !old_paths.contains(p.as_slice()));
        self.settle_changes(&mut files, come, ignored)?;
        let index_after = target_index(target)?;
        let index_after = self.snapshot(&canonical_index(index_after, self.store.algo()?))?;
        self.plan(index_after.clone(), planned, (&attrs, rescan), &mut files)?;
        Ok(CheckoutIntent {
            version: 1,
            workspace: self.workspace_identity()?,
            request_id: self.request_id.map(|id| crate::machine::hex(&id)),
            index_before: self.snapshot(&canonical_index(self.index()?, self.store.algo()?))?,
            index_after,
            files,
        })
    }
}

/// The index a checkout of `target` leaves in place, refused where a path
/// of it would be a file and a directory.
fn target_index(target: &[WorkEntry]) -> Res<Index> {
    let entry = |entry: &WorkEntry| IndexEntry {
        ctime: (0, 0),
        mtime: (0, 0),
        dev: 0,
        ino: 0,
        mode: entry.mode,
        uid: 0,
        gid: 0,
        size: 0,
        oid: entry.oid,
        flags: entry.path.len().min(0x0fff) as u16,
        extended_flags: None,
        path: entry.path.clone(),
    };
    let index = Index {
        version: 2,
        entries: target.iter().map(entry).collect(),
        extensions: Vec::new(),
    };
    index_file::ensure_sound(&index)?;
    Ok(index)
}

/// Says of a submodule directory left in place what git says. A command
/// that answers in JSON has no place for it.
pub(super) fn left_in_place(path: &BString) -> Res<()> {
    if !crate::diagnostics::json_mode() {
        let said = format!("warning: unable to rmdir '{path}': Directory not empty\n");
        crate::diagnostics::emit(said.as_bytes())?;
    }
    Ok(())
}

/// Removes the directory of a submodule at `abs`, which was empty when
/// the checkout was planned; one that holds something by now stays.
pub(super) fn remove_left_empty(abs: &Path, path: &BString) -> Res<()> {
    match std::fs::remove_dir(abs) {
        Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => left_in_place(path),
        removed => Ok(removed?),
    }
}

pub(super) fn holds_untracked(path: &BString) -> Box<dyn std::error::Error> {
    crate::machine::Failure::refusal(
        "precondition_failed",
        format!("checkout target '{path}' is a directory holding untracked files"),
    )
    .into()
}
