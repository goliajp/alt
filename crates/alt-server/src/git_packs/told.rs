//! What a Git client is told of a push: its report, and what it was refused for.

use super::*;

/// The report of a push as a Git client reads it: each of its updates taken, or
/// refused with `message`, and what fsck said of the pack where it refused it.
pub(super) fn report(
    head: &alt_wire::push::PushHead,
    message: Option<String>,
    outcome: &Result<()>,
) -> Result<Vec<u8>> {
    let commands: Vec<_> = head
        .updates
        .iter()
        .map(|update| match &message {
            Some(message) => alt_wire::push::CommandStatus::Ng {
                name: update.name.clone(),
                reason: message.clone(),
            },
            None => alt_wire::push::CommandStatus::Ok(update.name.clone()),
        })
        .collect();
    // what the pack or a rule of the repository refused, said of the object it is for
    let refused = match outcome {
        Err(Error::Fsck(oid, what) | Error::CommitRule(oid, what)) => {
            Some(format!("error: object {}: {what}\n", hex(oid)))
        }
        _ => None,
    };
    // a pack that a rule refuses was unpacked: its commits are what is refused
    let unpack = match outcome {
        Err(Error::Fsck(..)) => Err("index-pack abnormal exit"),
        _ => Ok(()),
    };
    let mut report = Vec::new();
    alt_wire::push::encode_report_status(&mut report, unpack, &commands)?;
    if !head.capabilities.iter().any(|cap| cap == "side-band-64k") {
        return Ok(report);
    }
    // what fsck says on band 2, which the client shows after `remote:`; the
    // report on band 1, closed by a flush packet
    let mut framed = Vec::with_capacity(report.len() + 16);
    if let Some(said) = &refused {
        framed.extend_from_slice(format!("{:04x}", said.len() + 5).as_bytes());
        framed.push(2);
        framed.extend_from_slice(said.as_bytes());
    }
    for chunk in report.chunks(65515) {
        framed.extend_from_slice(format!("{:04x}", chunk.len() + 5).as_bytes());
        framed.push(1);
        framed.extend_from_slice(chunk);
    }
    pkt::write_flush(&mut framed)?;
    Ok(framed)
}

/// What a Git client is told a push was refused for, where it was.
pub(super) fn refused_for(outcome: &Result<()>) -> Option<String> {
    match outcome {
        Ok(()) => None,
        Err(Error::OutcomeUnknown) => {
            Some("outcome unknown; inspect remote refs and the server request".to_owned())
        }
        Err(Error::Unauthorized) => Some("access revoked".to_owned()),
        // the operator can raise a limit; the pusher has to know which one it was
        Err(Error::Limit(what)) => Some(format!("server limit exceeded: {what}")),
        Err(Error::Busy(_)) => {
            Some("the packs of other pushes are being verified; push again".to_owned())
        }
        // as Git answers a pack its fsck refuses
        Err(Error::Fsck(..)) => Some("unpacker error".to_owned()),
        // which object and which rule is said beside the report
        Err(Error::CommitRule(..)) => {
            Some("a commit is refused by a rule of this repository".to_owned())
        }
        // a ref was moved or deleted after the client read where it was
        Err(Error::Repository(alt_repository_service::Error::Precondition(_)))
        | Err(Error::Precondition(CHANGED | alt_server_store::REFS_MOVED)) => {
            Some("a ref changed since it was read; fetch and push again".to_owned())
        }
        Err(Error::Precondition(alt_server_store::LOST_UNTOLD)) => Some(
            "a ref changed since it was read, and what it led to is more than is looked through; fetch and push again".to_owned(),
        ),
        // the next push writes the file anew
        Err(Error::Integrity(alt_server_store::SEGMENT_GONE)) => {
            Some("the server did not keep what this push wrote; push again".to_owned())
        }
        Err(error) if waited_out(error) => {
            Some("the repository was held by other work for as long as a push waits; push again".to_owned())
        }
        // nothing of the push, and nothing the one who pushes can change
        Err(error) if stored(error) || matches!(error, Error::Integrity(UNREAD)) => {
            Some("server storage failure; tell the administrator of the server".to_owned())
        }
        Err(_) => Some("publication rejected; inspect current refs and policy".to_owned()),
    }
}

/// Whether `error` is the database ending a statement of the push for what
/// other transactions held: a lock it did not get in the time a statement
/// waits for one, or one it was made to give way on. Nothing was published,
/// nothing is wrong with what is stored, and the same push may be taken the
/// next time. A statement ended for its own time is none of these: the wait
/// for a lock is over a second before that.
pub(super) fn waited_out(error: &Error) -> bool {
    let waited = ["40001", "40P01", "55P03"];
    matches!(error, Error::Database(error) if error.code().is_some_and(|code| waited.contains(&code)))
}

/// Whether a push ended in `error` for what the server stores, with whoever
/// runs the server yet to be told: the volume, the file system, the database,
/// or an object of the segments that is not given back to the publication.
pub(super) fn stored(error: &Error) -> bool {
    use alt_repository_service::Error as Graph;
    match error {
        Error::Io(_) | Error::Unavailable(_) | Error::Database(_) => !waited_out(error),
        Error::Integrity(what) | Error::Repository(Graph::Integrity(what)) => {
            alt_server_store::SEGMENT_READS.contains(what)
        }
        _ => false,
    }
}
