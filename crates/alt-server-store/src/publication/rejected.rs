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
