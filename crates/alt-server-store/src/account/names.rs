//! The login names accounts go by. Every time one is taken or given up is a
//! fact, only ever added to; the row of the name is what its facts come to.
use crate::database::Transaction;
use crate::{Error, Result, Store};

/// The rows of the names as their facts alone have them: the holder of the
/// first fact of a name, when that fact happened, and when the last one did
/// where it gave the name up.
const OF_FACTS: &str = "INSERT INTO alt_names(name,account,organization,claimed_at,retired_at) SELECT name,(array_agg(account ORDER BY sequence))[1],(array_agg(organization ORDER BY sequence))[1],(array_agg(occurred_at ORDER BY sequence))[1],CASE (array_agg(event ORDER BY sequence DESC))[1] WHEN 'given_up' THEN (array_agg(occurred_at ORDER BY sequence DESC))[1] END FROM alt_name_events GROUP BY name";

impl Store {
    /// Empties the rows of the names and makes them of their facts again: the
    /// rows are derived, and the facts are what is so. No name is taken or
    /// given up while it does. How many names there are.
    pub fn names_of_facts(&mut self) -> Result<u64> {
        let mut tx = self.client.transaction()?;
        tx.batch_execute("LOCK TABLE alt_name_events,alt_names IN SHARE ROW EXCLUSIVE MODE")?;
        tx.execute("DELETE FROM alt_names", &[])?;
        let made = tx.execute(OF_FACTS, &[])?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(made)
    }
}

/// how often an account takes another login name within [`RENAMED_WITHIN_MS`]
pub const RENAMES: i64 = 2;
pub const RENAMED_WITHIN_MS: i64 = 30 * 24 * 60 * 60 * 1000;

fn fact(tx: &mut Transaction<'_>, name: &str, account: &str, event: &str, time: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO alt_name_events(name,account,event,occurred_at,recorded_at) VALUES($1,$2,$3,$4,$4)",
        &[&name, &account, &event, &time],
    )?;
    Ok(())
}

/// `account` goes by `name` from `time` on: a name nobody had, or one it gave
/// up before. False, and nothing written, where the name is another holder's
/// or the one it goes by already.
pub(crate) fn taken(
    tx: &mut Transaction<'_>,
    name: &str,
    account: &str,
    time: i64,
) -> Result<bool> {
    let made = tx.execute(
        "INSERT INTO alt_names(name,account,claimed_at) VALUES($1,$2,$3) ON CONFLICT(name) DO UPDATE SET retired_at=NULL WHERE alt_names.account=$2 AND alt_names.retired_at IS NOT NULL",
        &[&name, &account, &time],
    )?;
    if made != 1 {
        return Ok(false);
    }
    fact(tx, name, account, "taken", time)?;
    Ok(true)
}

/// `account` goes by the name it has no longer, from `time` on
pub(crate) fn given_up(tx: &mut Transaction<'_>, account: &str, time: i64) -> Result<()> {
    let had = tx.query_opt(
        "UPDATE alt_names SET retired_at=$2 WHERE account=$1 AND retired_at IS NULL RETURNING name",
        &[&account, &time],
    )?;
    if let Some(row) = had {
        fact(tx, row.get(0), account, "given_up", time)?;
    }
    Ok(())
}

/// Refuses another name for `account` where it gave up [`RENAMES`] names
/// within [`RENAMED_WITHIN_MS`] before `time`, with how long until it may: the
/// facts of its names are what is counted, and nothing else is kept of it.
pub(crate) fn may_change(tx: &mut Transaction<'_>, account: &str, time: i64) -> Result<()> {
    let earlier = tx.query_opt(
        "SELECT occurred_at FROM alt_name_events WHERE account=$1 AND event='given_up' ORDER BY sequence DESC OFFSET $2 LIMIT 1",
        &[&account, &(RENAMES - 1)],
    )?;
    match earlier.map(|row| row.get::<_, i64>(0) + RENAMED_WITHIN_MS - time) {
        Some(left) if left > 0 => Err(Error::Attempts(left as u64)),
        _ => Ok(()),
    }
}
