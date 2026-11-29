//! An address nobody verified does not stay: it goes after a time, with a fact that says so.
use crate::Result;
use crate::database::Transaction;
use crate::store::{integer, now};

/// how long an address that nobody verified stays on the account that added it
pub const UNVERIFIED_EMAIL_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// Removes up to `limit` addresses nobody verified that were added at `before`
/// or earlier, with a fact for each: how many went.
pub(crate) fn over(tx: &mut Transaction<'_>, before: i64, limit: i64) -> Result<u64> {
    let time = integer(now(tx)?)?;
    // one that is being verified right now is left to whoever verifies it
    let gone = tx.query_one(
        "WITH gone AS (DELETE FROM alt_account_emails WHERE (account,email) IN (SELECT account,email FROM alt_account_emails WHERE verified_at IS NULL AND added_at<=$1 ORDER BY added_at LIMIT $2 FOR UPDATE SKIP LOCKED) RETURNING account,email_digest,digest_key), told AS (INSERT INTO alt_account_events(account,event,actor_kind,details,occurred_at,recorded_at) SELECT account,'email.removed','server',jsonb_build_object('email',email_digest,'key',digest_key,'why','unverified_too_long'),$3,$3 FROM gone) SELECT count(*) FROM gone",
        &[&before, &limit, &time],
    )?;
    crate::store::unsigned(gone.get(0))
}
