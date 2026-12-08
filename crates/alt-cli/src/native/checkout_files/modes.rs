//! The permissions of the files nothing tracks that a checkout takes
//! away or writes over, kept beside the index. The intent in the log says
//! of a file whether it can be executed and no more, as a tree does, and
//! a file nothing tracks may be one its owner alone reads. What takes the
//! checkout back puts such a file there with the permissions it had. A
//! file the index tracks is written as its mode says, whatever it had.
//! A program that knows nothing of this never looks here, and writes
//! every file as the intent has it.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;

use super::super::checkout_recovery::{CheckoutIntent, FileChange};
use super::super::recovery::durable_write;
use super::*;

const KEPT: &str = "kept-modes";

#[derive(alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
struct Kept {
    version: u32,
    /// the path, the snapshot of the content, the permissions
    files: Vec<(Vec<u8>, String, u32)>,
}

/// The permissions kept of a path with a content.
pub(in crate::native) type Modes = HashMap<(Vec<u8>, String), u32>;

/// The permissions a file of the mode `mode` is written with where none
/// are kept for it.
pub(super) fn plain(mode: u32) -> u32 {
    if mode == 0o100755 { 0o755 } else { 0o644 }
}

fn read(kept: &[u8]) -> Res<Modes> {
    let kept: Kept = alt_json::from_slice(kept)?;
    if kept.version != 1 {
        return Err("it is of a version this program does not know".into());
    }
    let files = kept.files.into_iter();
    Ok(files
        .map(|(path, content, mode)| ((path, content), mode))
        .collect())
}

/// What a file that is taken away is kept by, the permissions it has,
/// and whether its mode tells them.
type Taken = ((Vec<u8>, String), u32, bool);

/// The paths of the index `id` is the snapshot of.
type Tracked = std::collections::HashSet<BString>;

impl NativeRepo<'_> {
    /// What is kept, and why it could not be read where it could not: it
    /// is then taken for none, and stops nothing. The permissions are
    /// all that is lost with it.
    fn kept_modes(&self) -> (Modes, Option<String>) {
        match std::fs::read(self.index_path.with_file_name(KEPT)) {
            Ok(kept) => match read(&kept) {
                Ok(modes) => (modes, None),
                Err(e) => (Modes::new(), Some(e.to_string())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Modes::new(), None),
            Err(e) => (Modes::new(), Some(e.to_string())),
        }
    }

    /// Whether what a file held is still there to bring it back with.
    fn held(&self, content: &str) -> bool {
        let objects = self.store.alt_dir.join("recovery/objects");
        objects.join(content).exists()
    }

    fn tracked_in(&self, index: &str) -> Res<Tracked> {
        let index = Index::parse(&self.read_snapshot(index)?, self.store.algo()?)?;
        Ok(index.entries.into_iter().map(|entry| entry.path).collect())
    }

    /// The file `change` takes away, as it is there now: what it is kept
    /// by, its permissions, and whether its mode tells them.
    fn taken(&self, change: &FileChange) -> Res<Option<Taken>> {
        let file = |state: &&FileState| state.mode & 0o170000 == 0o100000;
        let Some(found) = change.before.as_ref().filter(file) else {
            return Ok(None);
        };
        let at = self.abs(&BString::from(change.path.clone()))?;
        let Some(meta) = at.symlink_metadata().ok().filter(|meta| meta.is_file()) else {
            return Ok(None);
        };
        let mode = meta.permissions().mode() & 0o7777;
        let kept_by = (change.path.clone(), found.contents.clone());
        Ok(Some((kept_by, mode, mode == plain(found.mode))))
    }

    /// Keeps, before the first of the `changes` of `intent` is made, the
    /// permissions of each file nothing tracks that they take away and
    /// that its mode does not tell. What was kept before stays, whatever
    /// command kept it: which commands an undo can still reach is not
    /// known here, and a file is never brought back with more
    /// permissions than it had. Only what is kept of a content that is
    /// no longer there to bring back is let go. Given: the permissions
    /// of the files the changes put back that nothing tracks after them.
    pub(in crate::native) fn keep_modes<'c>(
        &self,
        intent: &CheckoutIntent,
        changes: impl Iterator<Item = &'c FileChange>,
    ) -> Res<Modes> {
        let (had, unread) = self.kept_modes();
        let (mut before, mut after) = (None::<Tracked>, None::<Tracked>);
        let mut kept = had.clone();
        let mut back = Modes::new();
        for change in changes {
            let path = BString::from(change.path.clone());
            let key = |state: &FileState| (change.path.clone(), state.contents.clone());
            let put = change.after.as_ref().map(key);
            if let Some((put, mode)) = put.and_then(|put| had.get(&put).map(|mode| (put, *mode))) {
                if after.is_none() {
                    after = Some(self.tracked_in(&intent.index_after)?);
                }
                if !after.as_ref().is_some_and(|after| after.contains(&path)) {
                    back.insert(put.clone(), mode);
                    kept.insert(put, mode);
                }
            }
            let Some((taken, mode, told)) = self.taken(change)? else {
                continue;
            };
            if told && !kept.contains_key(&taken) {
                continue;
            }
            if before.is_none() {
                before = Some(self.tracked_in(&intent.index_before)?);
            }
            // a file the index tracks has the permissions its mode gave
            // it, and takes the place of nothing that is kept
            if before.as_ref().is_some_and(|before| before.contains(&path)) {
                continue;
            }
            // what nothing tracks and is there now is what the path has
            match told {
                true => drop(kept.remove(&taken)),
                false => drop(kept.insert(taken, mode)),
            }
        }
        if kept != had || unread.is_some() {
            kept.retain(|(_, content), _| self.held(content));
            self.write_modes(kept, unread)?;
        }
        Ok(back)
    }

    /// Writes what is kept. The checkout is under way by now: where the
    /// record cannot be written that is said, and the files come back as
    /// their modes say. So is, in the same line, that it could not be
    /// read, for the reason `unread`.
    fn write_modes(&self, kept: Modes, unread: Option<String>) -> Res<()> {
        let place = self.index_path.with_file_name(KEPT);
        let said = match (written(&place, kept), unread) {
            (Ok(()), None) => return Ok(()),
            (Ok(()), Some(why)) => format!(
                "warning: the permissions kept of the files that gave way to a checkout cannot \
                 be read, and none are taken to be kept: '{}': {why}\n",
                place.display()
            ),
            (Err(e), _) => format!(
                "warning: the permissions of the files that give way to a checkout cannot be \
                 kept, and such a file comes back as its mode says: '{}': {e}; move what is \
                 there away\n",
                place.display()
            ),
        };
        Ok(crate::diagnostics::emit(said.as_bytes())?)
    }
}

fn written(place: &Path, kept: Modes) -> Res<()> {
    if kept.is_empty() {
        return match std::fs::remove_file(place) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let mut files: Vec<_> = kept.into_iter().collect();
    files.sort();
    let files = files.into_iter();
    let kept = Kept {
        version: 1,
        files: files
            .map(|((path, content), mode)| (path, content, mode))
            .collect(),
    };
    Ok(durable_write(place, &alt_json::to_vec(&kept)?)?)
}
