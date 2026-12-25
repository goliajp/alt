//! Content that is registered as stored, and that the bytes store no longer has.
use crate::{ByteStore, Error, Result, SegmentLocation};
use alt_remote_protocol::Scope;

/// Why content that did not read is lost. A failure that says nothing of the content,
/// of the disk or for want of a permission, is given back; where the volume itself is
/// not there, so is that.
pub(crate) fn lost(bytes: &ByteStore, error: Error) -> Result<String> {
    use std::io::ErrorKind::{NotFound, UnexpectedEof};
    let why = match error {
        Error::Io(error) if matches!(error.kind(), NotFound | UnexpectedEof) => error.to_string(),
        // a file of another type or size, or a segment that is none or does not have it
        Error::Integrity(why) | Error::Limit(why) => why.into(),
        error => return Err(error),
    };
    bytes.check_volume()?;
    Ok(why)
}

/// Tells whoever runs the server that content was lost and is asked for again.
pub(crate) fn tell(scope: &Scope, digest: &str, place: Option<&SegmentLocation>, why: &str) {
    alt_server_telemetry::storage_failed(
        &scope.repository_instance_id,
        place.map(|place| place.segment_id.as_str()),
        &format!("content {digest} is lost: {why}"),
    );
}
