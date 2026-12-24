//! The segments of a repository opened from their files, and what is told of
//! one that is not.

use crate::{Error, Result};
use alt_pack_segment::{Segment, SegmentSet};
use std::sync::Arc;

pub(crate) const INLINE: &str =
    "SELECT inline FROM alt_pack_segments WHERE repository=$1 AND segment_id=$2";

/// What a push is refused with where a live segment of its repository is not
/// read: whoever runs the server was told which, and what reading it ended in.
pub const SEGMENTS_UNREAD: &str = "stored pack segments are not read";

/// A segment that is not opened, by its id, and what opening it ended in.
pub(super) type Unopened = (String, alt_pack_segment::Error);

/// The segments `ids` of a repository, opened. `inline` gives what the row of
/// a segment holds of it.
pub(crate) fn opened(
    bytes: &crate::ByteStore,
    repository: &str,
    ids: &[(String, bool)],
    inline: &mut dyn FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<SegmentSet> {
    opened_or(bytes, repository, ids, inline)?
        .map_err(|_| Error::Integrity("pack segment unavailable"))
}

/// [`opened`], or the first of them that is not.
pub(super) fn opened_or(
    bytes: &crate::ByteStore,
    repository: &str,
    ids: &[(String, bool)],
    inline: &mut dyn FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<std::result::Result<SegmentSet, Unopened>> {
    let mut segments = Vec::with_capacity(ids.len());
    for (id, held) in ids {
        let path = super::segment_file(bytes.root(), repository, id)?;
        let cached = crate::open_segments::get(&path);
        let segment = match cached {
            Some(segment) => segment,
            None => {
                if *held {
                    // the file of an unsettled segment was never flushed; the row is the truth
                    let content = inline(id)?.ok_or(Error::Integrity("pack segment bytes"))?;
                    bytes.check_volume()?;
                    // under a name of its own: another request, or a command of the
                    // operator, may be writing the same segment out
                    let mut nonce = [0u8; 8];
                    alt_os::random::fill(&mut nonce)?;
                    let staging =
                        path.with_extension(format!("{}.restore", u64::from_le_bytes(nonce)));
                    std::fs::write(&staging, &content)?;
                    std::fs::rename(&staging, &path)?;
                }
                let segment = match Segment::open(&path) {
                    Ok(segment) => Arc::new(segment),
                    Err(error) => return Ok(Err((id.clone(), error))),
                };
                crate::open_segments::insert(path, segment.clone());
                segment
            }
        };
        segments.push(segment);
    }
    Ok(Ok(SegmentSet::new(segments)))
}

/// A live segment a push found unopened with nothing that retires segments to
/// account for it, told to whoever runs the server: what the push is refused
/// with tells the one who pushes only that it is nothing of the push.
pub(super) fn unread(repository: &str, (id, error): Unopened) -> Error {
    alt_server_telemetry::storage_failed(repository, Some(&id), &segment_failure(&error));
    Error::Integrity(SEGMENTS_UNREAD)
}

/// What reading a segment ended in, as whoever runs the server is told it:
/// with the error of the system where it was one, which the error alone does
/// not tell.
pub fn segment_failure(error: &alt_pack_segment::Error) -> String {
    match error {
        alt_pack_segment::Error::Io(error) => format!("io: {error}"),
        other => other.to_string(),
    }
}

/// where the directory holding one repository's segments is, made or not:
/// nothing is looked at nor written for it
pub(crate) fn pack_directory_named(root: &std::path::Path, repository: &str) -> std::path::PathBuf {
    let name = alt_hash::blake3::hash(repository.as_bytes()).to_hex();
    root.join("packs").join(&name[..32])
}

/// directory holding one repository's segments, created on first use; given
/// only where the volume is there, for whoever writes in it
pub(crate) fn pack_directory_at(
    bytes: &crate::ByteStore,
    repository: &str,
) -> Result<std::path::PathBuf> {
    bytes.check_volume()?;
    let root = bytes.root();
    let packs = root.join("packs");
    let path = pack_directory_named(root, repository);
    if !path.is_dir() {
        std::fs::create_dir_all(&path)?;
        std::fs::File::open(&packs)?.sync_all()?;
        std::fs::File::open(root)?.sync_all()?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::segment_failure;
    use alt_pack_segment::Error;

    #[test]
    fn a_failure_of_the_system_is_told_with_its_error() {
        let system = std::io::Error::from_raw_os_error(5);
        let told = format!("io: {system}");
        assert_eq!(segment_failure(&Error::Io(system)), told);
        assert!(told.contains("os error 5"), "{told}");
        let corrupt = Error::Corrupt("entry checksum");
        assert_eq!(segment_failure(&corrupt), "segment corrupt: entry checksum");
    }
}
