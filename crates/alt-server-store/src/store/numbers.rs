//! Numbers as the database keeps them, and the time it tells.

use crate::database::Transaction;
use crate::{Error, Result};

pub(crate) fn integer(value: u64) -> Result<i64> {
    value
        .try_into()
        .map_err(|_| Error::Limit("database integer range"))
}
pub(crate) fn unsigned(value: i64) -> Result<u64> {
    value
        .try_into()
        .map_err(|_| Error::Integrity("negative database counter"))
}
/// The time leases, expiries and the Cloud clock barrier are judged by: the
/// database clock, unless the session has been set to a time of its own in
/// `alt.clock_ms` (see [`crate::Store::clock_at`]).
macro_rules! now_ms {
    () => {
        "coalesce(nullif(current_setting('alt.clock_ms',true),'')::bigint,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"
    };
}
pub(crate) use now_ms;
pub(crate) fn now(tx: &mut Transaction<'_>) -> Result<u64> {
    unsigned(tx.query_one(concat!("SELECT ", now_ms!()), &[])?.get(0))
}
