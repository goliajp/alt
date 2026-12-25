//! Git smart HTTP pushes over verified pack segments: a push is verified once and stored
//! as one immutable segment published with its refs.

use crate::Output;
use alt_git_codec::{HashAlgo, ObjectId};
use alt_pack_segment::{Oid, Segment, SegmentSet};
use alt_remote_protocol::{Manifest, ObjectFormat, Publication, RefUpdate, RequestKey, VERSION};
use alt_server_store::{Credential, Error, NewSegment, PackView, Result, Store, ancestor};
use alt_wire::pkt;
use std::{
    collections::BTreeSet,
    io::{Read, Seek, Write},
    os::unix::fs::OpenOptionsExt,
    sync::Arc,
};

mod made;
mod published;
mod told;
use published::{Spooled, publish, spool};
use told::{refused_for, report, stored};

pub(crate) fn raw(oid: ObjectId) -> Oid {
    oid.as_bytes().try_into().expect("sha1 object id")
}

pub(crate) fn id(oid: &Oid) -> ObjectId {
    ObjectId::from_bytes(HashAlgo::Sha1, oid).expect("sha1 object id")
}

pub(crate) fn segment_error(error: alt_pack_segment::Error) -> Error {
    use alt_pack_segment::Error as E;
    match error {
        E::Io(error) => Error::Io(error),
        E::Limit(reason) => Error::Limit(reason),
        E::Busy(reason) => Error::Busy(reason),
        E::GivenUp => Error::Busy("the request is waited for no longer"),
        E::Unsafe(oid, what) => Error::Fsck(oid, what),
        E::Format(reason) | E::Corrupt(reason) => Error::Integrity(reason),
        E::Stored(..) => Error::Integrity(UNREAD),
        E::Dangling(..) | E::MissingBase(_) | E::NotFound(_) => {
            Error::Integrity("pack references an unavailable object")
        }
    }
}

/// What a read of the segments `of` a repository ended in, for a pack that is
/// verified: an object they hold that is not read is nothing of the push, and
/// is told as [`verifying_error`] tells it, with or without a segment to name.
pub(crate) fn stored_error(of: (&str, &[String]), error: alt_pack_segment::Error) -> Error {
    let unnamed =
        (!matches!(error, alt_pack_segment::Error::Stored(..))).then(|| error.to_string());
    match verifying_error(of, error) {
        Error::Integrity(_) => {
            if let Some(error) = unnamed {
                alt_server_telemetry::storage_failed(of.0, None, &error);
            }
            Error::Integrity(UNREAD)
        }
        other => other,
    }
}

/// [`segment_error`] for a pack verified behind the segments `ids` of
/// `repository`: one of them that was not read is told to whoever runs the
/// server, with what the read ended in, and nothing of it to the one who pushes.
pub(crate) fn verifying_error(
    (repository, ids): (&str, &[String]),
    error: alt_pack_segment::Error,
) -> Error {
    if let alt_pack_segment::Error::Stored(at, why) = &error {
        let why = alt_server_store::segment_failure(why);
        alt_server_telemetry::storage_failed(repository, Some(&ids[*at]), &why);
    }
    segment_error(error)
}

/// what a push is refused with where the segments of its repository are not
/// read, which whoever runs the server was told where it was found
const UNREAD: &str = alt_server_store::SEGMENTS_UNREAD;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn receive(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    source: &mut dyn Read,
    view: PackView,
    room: Option<crate::git::Verifying>,
) -> Result<Output> {
    let limits = store.limits();
    // Before a body too large for its buffer, git sends a lone flush packet to probe
    // authentication; it expects an empty success and then sends the real request.
    let mut probe = [0u8; 4];
    let mut filled = 0;
    while filled < probe.len() {
        match source.read(&mut probe[filled..])? {
            0 => break,
            count => filled += count,
        }
    }
    let mut rest = [0u8; 1];
    let more = if filled == probe.len() {
        source.read(&mut rest)?
    } else {
        0
    };
    if &probe[..filled] == b"0000" && more == 0 {
        return Ok(Output::Bytes {
            content_type: "application/x-git-receive-pack-result",
            bytes: Vec::new(),
        });
    }
    // the commands are read a few bytes at a time and the body is a file
    let mut replay = std::io::BufReader::new(
        std::io::Cursor::new([&probe[..filled], &rest[..more]].concat()).chain(source),
    );
    let source: &mut dyn Read = &mut replay;
    let head = alt_wire::push::parse_push_request_head_bounded(
        &mut (&mut *source).take(limits.request_bytes as u64),
        HashAlgo::Sha1,
        limits.ref_updates,
        8192,
    )
    .map_err(|_| Error::Integrity("Git receive commands"))?;
    if head.updates.is_empty() {
        return Err(Error::Integrity("empty Git push"));
    }
    // as in Git, capabilities the server does not know are ignored, not refused
    let mut names = BTreeSet::new();
    for update in &head.updates {
        alt_remote_protocol::validate_ref_name(&update.name)?;
        if !names.insert(&update.name) || (update.old.is_none() && update.new.is_none()) {
            return Err(Error::Integrity("invalid or duplicate Git update"));
        }
    }
    // A pack that fits with its row is handled in memory. A larger one goes straight
    // into its segment file and is read back through a mapping, so its size is never
    // held on the heap.
    let mut pack = Vec::new();
    let inline = alt_server_store::INLINE_SEGMENT_BYTES;
    (&mut *source)
        .take(inline as u64 + 1)
        .read_to_end(&mut pack)?;
    let mut spooled = None;
    let mut unwritten = None;
    if pack.len() > inline {
        match spool(store, repository, &pack, source, limits.total_bytes) {
            Ok(written) => spooled = Some(written),
            // told as where a smaller pack is not written
            Err(error) if stored(&error) => unwritten = Some(error),
            Err(error) => return Err(error),
        }
        pack = Vec::new();
    }
    let mut created = spooled.as_ref().map(|spooled| spooled.path.clone());
    let mut published = false;
    let result = match (&mut spooled, unwritten) {
        (_, Some(error)) => Err(error),
        (
            Some(Spooled {
                id,
                path,
                file,
                pack,
                ..
            }),
            None,
        ) => publish(
            store,
            credential,
            repository,
            &view,
            &head,
            (pack, room),
            Some((id, path, file)),
            &mut created,
            &mut published,
        ),
        (None, None) => publish(
            store,
            credential,
            repository,
            &view,
            &head,
            (&pack, room),
            None,
            &mut created,
            &mut published,
        ),
    };
    // an unknown outcome may be a committed row: the sweep removes the file if it is not
    if !published
        && !matches!(result, Err(Error::OutcomeUnknown))
        && let Some(path) = &created
    {
        // nothing references an unpublished segment
        let _ = std::fs::remove_file(path);
    }
    let (request, outcome) = match result {
        Ok(request) => (request, Ok(())),
        Err(error) => (None, Err(error)),
    };
    let reported = head.capabilities.iter().any(|cap| cap == "report-status");
    if let Err(error) = &outcome
        && stored(error)
        // the request that ends in this one tells of it
        && (reported || !matches!(error, Error::Unavailable(_)))
    {
        // the one who pushes is sent to whoever runs the server, who finds it here
        let repository = &view.scope.repository_instance_id;
        alt_server_telemetry::storage_failed(repository, None, error);
    }
    let message = refused_for(&outcome);
    if !reported {
        outcome?;
        return Ok(Output::Bytes {
            content_type: "application/x-git-receive-pack-result",
            bytes: Vec::new(),
        });
    }
    let body = report(&head, message, &outcome)?;
    match request {
        Some(request) => Ok(Output::GitReport {
            bytes: body,
            request,
        }),
        None => Ok(Output::Bytes {
            content_type: "application/x-git-receive-pack-result",
            bytes: body,
        }),
    }
}

/// what a push is refused with where a ref it updates moved after it was read
const CHANGED: &str = "reference changed since it was read";
