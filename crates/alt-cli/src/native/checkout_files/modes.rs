//! The permissions of the files a checkout takes away or writes over,
//! kept beside the index. The intent in the log says of a file whether it
//! can be executed and no more, as a tree does, and a file nothing tracks
//! may be one its owner alone reads. What takes the checkout back puts
//! such a file there with the permissions it had. A program that knows
//! nothing of this never looks here, and writes the file as the intent
//! has it.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;

use super::super::checkout_recovery::CheckoutIntent;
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
pub(super) type Modes = HashMap<(Vec<u8>, String), u32>;

/// The permissions a file of the mode `mode` is written with where none
/// are kept for it.
pub(super) fn plain(mode: u32) -> u32 {
    if mode == 0o100755 { 0o755 } else { 0o644 }
}

impl NativeRepo<'_> {
    pub(super) fn kept_modes(&self) -> Res<Modes> {
        let kept = match std::fs::read(self.index_path.with_file_name(KEPT)) {
            Ok(kept) => kept,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Modes::new()),
            Err(e) => return Err(e.into()),
        };
        let kept: Kept = alt_json::from_slice(&kept)?;
        if kept.version != 1 {
            let why = "unsupported record of kept permissions";
            return Err(crate::machine::Failure::refusal("unsupported_record", why).into());
        }
        let files = kept.files.into_iter();
        Ok(files
            .map(|(path, content, mode)| ((path, content), mode))
            .collect())
    }

    /// Keeps, before the first file of `intent` is written, the
    /// permissions of each file it finds that its mode does not tell,
    /// and those kept before of the files it puts back. What was kept of
    /// any other file is let go: only the last checkout is taken back.
    pub(in crate::native) fn keep_modes(&self, intent: &CheckoutIntent) -> Res<()> {
        let before = self.kept_modes()?;
        let mut files = Vec::new();
        for change in &intent.files {
            if let Some(after) = &change.after {
                let back = (change.path.clone(), after.contents.clone());
                if let Some(mode) = before.get(&back) {
                    files.push((back.0, back.1, *mode));
                }
            }
            let file = |state: &&FileState| state.mode & 0o170000 == 0o100000;
            let Some(found) = change.before.as_ref().filter(file) else {
                continue;
            };
            let at = self.abs(&BString::from(change.path.clone()))?;
            let Some(meta) = at.symlink_metadata().ok().filter(|meta| meta.is_file()) else {
                continue;
            };
            let mode = meta.permissions().mode() & 0o7777;
            if mode != plain(found.mode) {
                files.push((change.path.clone(), found.contents.clone(), mode));
            }
        }
        let place = self.index_path.with_file_name(KEPT);
        if files.is_empty() {
            return match std::fs::remove_file(place) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        }
        let kept = Kept { version: 1, files };
        Ok(durable_write(&place, &alt_json::to_vec(&kept)?)?)
    }
}
