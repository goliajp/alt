//! A request that is refused for good, with what it was refused for.
use super::*;
use alt_remote_protocol::{ErrorCode, Failure, Retry};

/// The request of `work`, whose row is `row`, is rejected with `message`: what
/// it reserved is given back, and whoever asks for it again is told the same.
pub(super) fn recorded(
    tx: &mut Transaction<'_>,
    work: &PublicationWork,
    row: &alt_pg::Row,
    code: ErrorCode,
    message: String,
) -> Result<()> {
    let result = RequestState::Rejected {
        digest: row.get("digest"),
        failure: Failure {
            code,
            message,
            request: Some(work.key.clone()),
            retry: Retry::NewIntent,
        },
    };
    finish(
        tx,
        &work.key,
        "rejected",
        &Jsonb::from(&result)?,
        unsigned(row.get("reserved_bytes"))?,
    )
}

/// Holds the refs the request of `work` updates, as `actor`, to the rules of
/// the policies of `current`: what they come to reach is read from the
/// segments `live` and the one the request was packed into, within `steps`
/// commits. Where a rule refuses the request it is rejected with what the
/// rule says, which is given back for the caller to commit and tell.
pub(super) fn by_rule(
    tx: &mut Transaction<'_>,
    (work, row): (&PublicationWork, &alt_pg::Row),
    (current, actor, steps): (&alt_repository_service::RepositorySnapshot, &str, usize),
    (live, made): (
        &alt_pack_segment::SegmentSet,
        Option<&crate::packs::Materialized>,
    ),
) -> Result<Option<Error>> {
    let made = made.map(|made| made.segment.clone());
    let reached =
        alt_pack_segment::SegmentSet::new(live.segments().iter().cloned().chain(made).collect());
    let by = (&work.publication.refs[..], actor, steps);
    match crate::commit_rules::held_to(tx, current, by, &reached) {
        Err(error @ Error::CommitRule(..)) => {
            recorded(tx, work, row, ErrorCode::Forbidden, error.to_string())?;
            Ok(Some(error))
        }
        held => held.map(|()| None),
    }
}
