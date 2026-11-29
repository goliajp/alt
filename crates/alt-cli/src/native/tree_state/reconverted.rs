//! Files whose entry a checkout leaves as it is while it changes an
//! attribute file above them. Where that changes how such a file is
//! stored, a checkout that makes the tree that of a commit writes the
//! file again as the tree it leaves asks, so that the file is what a
//! checkout of its entry makes: but only a file that held, byte for
//! byte, what a checkout wrote before. Any other stays and is read by
//! the next scan, as every such file is after a command that writes the
//! paths it was given. What was recorded of a file stored as before
//! stands.

use std::collections::{HashMap, HashSet};

use alt_worktree::{Locked, Snapshot};

use super::super::checkout_recovery::{FileChange, FileState};
use super::super::*;
use super::planned::{Planned, PlannedFile, Rescan, attributes_dir, beneath};

impl Rescan {
    /// Whether the regular file at `path` lies beneath an attribute file
    /// the checkout changes and is stored another way than under `was`.
    fn converts_anew(&self, was: &Rescan, mode: u32, path: &[u8]) -> bool {
        if mode & 0o170000 != 0o100000 || !self.dirs.iter().any(|dir| beneath(path, dir)) {
            return false;
        }
        let sent = |r: &Rescan| r.lfs.as_ref().is_some_and(|rules| rules.matches(path));
        let (now, then) = (self.attrs.attributes(path), was.attrs.attributes(path));
        sent(self) != sent(was)
            || now.conversion != then.conversion
            || now.ident != then.ident
            || now.filter != then.filter
    }
}

impl NativeRepo<'_> {
    /// Takes the checkout that ends with the index `index`, writes
    /// `changes` and of them `files` from entries, for the one this
    /// command makes next: nothing written before it is a file of this
    /// plan. `under` is what its files are written under and how a scan
    /// stores them afterwards. Adds to `changes` the files written again
    /// for the attribute files that change, and returns their paths.
    pub(in crate::native) fn plan(
        &self,
        index: String,
        mut files: HashMap<Vec<u8>, PlannedFile>,
        under: (&convert::Converter, Rescan),
        changes: &mut Vec<FileChange>,
    ) -> Res<Vec<BString>> {
        let (attrs, rescan) = under;
        let again = self.write_again(&index, attrs, &rescan, &mut files, changes)?;
        rescan.check()?;
        self.written.borrow_mut().clear();
        *self.planned.borrow_mut() = Some(Planned { index, files });
        Ok(again)
    }

    fn write_again(
        &self,
        index: &str,
        attrs: &convert::Converter,
        rescan: &Rescan,
        files: &mut HashMap<Vec<u8>, PlannedFile>,
        changes: &mut Vec<FileChange>,
    ) -> Res<Vec<BString>> {
        let mut again = Vec::new();
        if rescan.dirs.is_empty() || !rescan.whole {
            return Ok(again);
        }
        let was = self.rescan(&[], true)?;
        let index = Index::parse(&self.read_snapshot(index)?, self.store.algo()?)?;
        let file_mode = self.scan_inputs()?.file_mode;
        let listed: HashSet<Vec<u8>> = changes.iter().map(|c| c.path.clone()).collect();
        for e in index.entries.iter().filter(|e| e.stage() == 0) {
            if listed.contains(e.path.as_slice()) || !rescan.converts_anew(&was, e.mode, &e.path) {
                continue;
            }
            let entry = WorkEntry {
                path: e.path.clone(),
                oid: e.oid,
                mode: e.mode,
            };
            let Some(change) = self.written_again(&entry, &was, attrs, rescan, file_mode)? else {
                continue;
            };
            files.extend(change.1.map(|file| (e.path.to_vec(), file)));
            changes.push(change.0);
            again.push(e.path.clone());
        }
        was.check()?;
        Ok(again)
    }

    /// The change that writes the file of `entry` again as `attrs` ask,
    /// and that file as one planned: none unless the file holds, byte
    /// for byte, what a checkout of the entry wrote under `was`, and
    /// other bytes than one writes under `attrs`. A file that holds
    /// anything else may hold what its blob does not give back, and is
    /// not written; nor is one of which either cannot be told, a filter
    /// failing. Nothing is kept of a file that is not written.
    fn written_again(
        &self,
        entry: &WorkEntry,
        was: &Rescan,
        attrs: &convert::Converter,
        rescan: &Rescan,
        file_mode: bool,
    ) -> Res<Option<(FileChange, Option<PlannedFile>)>> {
        let Some((mode, found)) = self.found_file(entry, file_mode)? else {
            return Ok(None);
        };
        let blob = self.blob_bytes(entry.oid)?;
        let wrote = |under: &convert::Converter| self.made_of(entry, &blob, under);
        let (Ok(then), Ok(now)) = (wrote(&was.attrs), wrote(attrs)) else {
            return Ok(None);
        };
        let written = now.as_deref().unwrap_or(&blob);
        if then.as_deref().unwrap_or(&blob) != found || written == found {
            return Ok(None);
        }
        let contents = self.snapshot(&found)?;
        let (after, file) = self.written_state(entry, &blob, written, rescan)?;
        let change = FileChange {
            path: entry.path.to_vec(),
            before: Some(FileState { mode, contents }),
            after: Some(after),
        };
        Ok(Some((change, file)))
    }

    /// The mode and the content of the regular file found for `entry`;
    /// none where there is no such file, or it has another mode than the
    /// entry and modes count.
    fn found_file(&self, entry: &WorkEntry, file_mode: bool) -> Res<Option<(u32, Vec<u8>)>> {
        use std::os::unix::fs::PermissionsExt;
        let path = entry.path.as_slice();
        for (at, _) in path.iter().enumerate().filter(|(_, b)| **b == b'/') {
            let above = self.abs(&BString::from(path[..at].to_vec()))?;
            if !above.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                return Ok(None);
            }
        }
        let abs = self.abs(&entry.path)?;
        let Some(meta) = abs.symlink_metadata().ok().filter(|m| m.is_file()) else {
            return Ok(None);
        };
        let mode = match meta.permissions().mode() & 0o111 {
            0 => 0o100644,
            _ => 0o100755,
        };
        match file_mode && mode != entry.mode {
            true => Ok(None),
            false => Ok(Some((mode, std::fs::read(&abs)?))),
        }
    }

    /// Where a checkout that made `changes` changed an attribute file:
    /// the lock on the snapshot, taken before the snapshot is read, so
    /// that no other process writes it until this one has. What was
    /// recorded of a file under the attribute file before would
    /// otherwise stay in what such a process wrote in between.
    pub(super) fn lock_converted(&self, changes: &[FileChange]) -> Option<Option<Locked>> {
        let converts = |change: &FileChange| attributes_dir(&change.path).is_some();
        let lock = || Snapshot::lock(&self.snapshot_path(), super::REREAD_WAITS);
        changes.iter().any(converts).then(|| lock().ok()?.ok())
    }

    /// Keeps `next`, the snapshot of such a checkout, under `lock`.
    /// Where it has no lock or cannot write, the snapshot file is
    /// removed: it is a cache, and none says less than one that says of
    /// a file what held under the attribute file before.
    pub(super) fn keep_converted(&self, next: &mut Snapshot, lock: Option<Locked>) {
        let path = self.snapshot_path();
        let kept = lock.is_some_and(|lock| matches!(next.save_under(&path, &lock), Ok(true)));
        match kept {
            true => super::HELD.put(&path, next),
            false => drop(std::fs::remove_file(&path)),
        }
    }

    /// Takes back from `next` what was recorded of each file that the
    /// attribute files among `changes`, now made, have stored another
    /// way than those before them; whether of any.
    pub(super) fn forget_converted(
        &self,
        next: &mut Snapshot,
        changes: &[FileChange],
    ) -> Res<bool> {
        let mut before = Vec::new();
        for change in changes {
            let Some(dir) = attributes_dir(&change.path) else {
                continue;
            };
            let file = change.before.as_ref();
            let file = file.filter(|state| state.mode & 0o170000 == 0o100000);
            let content = file.map(|state| self.read_snapshot(&state.contents));
            before.push((dir.to_vec(), content.transpose()?));
        }
        if before.is_empty() {
            return Ok(false);
        }
        let was = self.rescan(&before, true)?;
        let mut now = self.rescan(&[], true)?;
        now.dirs = before.into_iter().map(|(dir, _)| dir).collect();
        let mut any = false;
        for at in 0..next.entries.len() {
            let recorded = next.entries[at].stat.is_some();
            if recorded && now.converts_anew(&was, next.entries[at].mode, next.path(at)) {
                next.set_stat(at, None);
                any = true;
            }
        }
        was.check()?;
        now.check()?;
        Ok(any)
    }
}
