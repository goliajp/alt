//! Files whose entry a checkout leaves as it is while it changes an
//! attribute file above them. Where that changes how such a file is
//! stored, the checkout writes it again as the tree it leaves asks, so
//! that the file is what a checkout of its entry makes; a file that
//! holds a change of the user's stays and is read by the next scan. What
//! was recorded of a file stored as before stands.

use std::collections::{HashMap, HashSet};

use alt_worktree::Snapshot;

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
        if rescan.dirs.is_empty() {
            return Ok(again);
        }
        let was = self.rescan(&[])?;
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
            let Some(before) = self.held_unchanged(&entry, &was, file_mode)? else {
                continue;
            };
            let (after, file) = self.target_state(&entry, attrs, rescan)?;
            if before != after {
                files.extend(file.map(|file| (e.path.to_vec(), file)));
                changes.push(FileChange {
                    path: e.path.to_vec(),
                    before: Some(before),
                    after: Some(after),
                });
                again.push(e.path.clone());
            }
        }
        was.check()?;
        Ok(again)
    }

    /// The file of `entry` as it is found, where a scan under `was` finds
    /// the blob of the entry in it: none where it holds anything else,
    /// which writing it again would lose.
    fn held_unchanged(
        &self,
        entry: &WorkEntry,
        was: &Rescan,
        file_mode: bool,
    ) -> Res<Option<FileState>> {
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
        if file_mode && mode != entry.mode {
            return Ok(None);
        }
        let content = std::fs::read(&abs)?;
        let pointer = was.lfs.as_ref();
        let pointer = pointer.and_then(|rules| lfs::lfs_clean(rules, path, &content));
        let stored =
            pointer.or_else(|| self.stored_form_of(&was.attrs, Some(entry.oid), path, &content));
        let stored = stored.as_deref().unwrap_or(&content);
        if ObjectId::hash_object(self.store.algo()?, ObjectKind::Blob, stored) != entry.oid {
            return Ok(None);
        }
        let contents = self.snapshot(&content)?;
        Ok(Some(FileState { mode, contents }))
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
        let was = self.rescan(&before)?;
        let mut now = self.rescan(&[])?;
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
