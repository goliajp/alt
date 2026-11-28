//! The data step of schema 25. Every browser account of the older schema becomes
//! an account with an id of its own. The text its credentials, grants and requests
//! were issued to stays what the account is called on the protocol: a client has
//! it saved beside its token, and receipts that were signed name it. The login
//! name is the one its owner signs in with, rewritten where the rule that names
//! now follow does not take it. A session that was open stays open.

use crate::account::{login_name, migrated_name, new_id, unused};
use crate::database::Transaction;
use crate::store::{integer, now};
use crate::{Jsonb, Result};

/// Runs inside the migration transaction, between the two halves of the version:
/// the new tables are there, and the old ones are not yet gone.
pub(crate) fn accounts(tx: &mut Transaction<'_>) -> Result<()> {
    let time = integer(now(tx)?)?;
    let rows = tx.query(
        "SELECT actor_id,login_name,display_name,password_hash,administrator,disabled,generation FROM alt_web_accounts ORDER BY actor_id COLLATE \"C\"",
        &[],
    )?;
    // a login name the rule takes stays what it is: only the others are rewritten,
    // around the ones that stay
    let kept = |row: &alt_pg::Row| login_name(row.get(1)).is_ok();
    let mut taken: std::collections::BTreeSet<String> =
        (rows.iter().filter(|row| kept(row)).map(|row| row.get(1))).collect();
    for row in rows {
        let (actor, login): (String, String) = (row.get(0), row.get(1));
        let name = match kept(&row) {
            true => login.clone(),
            false => unused(&migrated_name(&login), &mut taken),
        };
        let display_name: String = row.get(2);
        let hash: String = row.get(3);
        let state = if row.get(5) { "disabled" } else { "active" };
        let id = new_id();
        tx.execute(
            "INSERT INTO alt_accounts(id,actor_id,kind,state,administrator,generation,created_at) VALUES($1,$2,'human',$3,$4,$5,$6)",
            &[&id, &actor, &state, &row.get::<_, bool>(4), &row.get::<_, i64>(6), &time],
        )?;
        tx.execute(
            "INSERT INTO alt_account_profiles(account,display_name) VALUES($1,$2)",
            &[&id, &display_name],
        )?;
        tx.execute(
            "INSERT INTO alt_names(name,account,claimed_at) VALUES($1,$2,$3)",
            &[&name, &id, &time],
        )?;
        tx.execute(
            "INSERT INTO alt_account_passwords(account,hash,set_at) VALUES($1,$2,$3)",
            &[&id, &hash, &time],
        )?;
        let details = Jsonb(alt_json::json!({"schema":25,"renamed":name != login}));
        tx.execute(
            "INSERT INTO alt_account_events(account,event,actor_kind,details,occurred_at,recorded_at) VALUES($1,'account.migrated','operator',$2,$3,$3)",
            &[&id, &details, &time],
        )?;
    }
    tx.execute(
        "UPDATE alt_web_sessions s SET account=a.id,last_used_at=s.created_at,confirmed_at=s.created_at FROM alt_accounts a WHERE a.actor_id=s.actor_id",
        &[],
    )?;
    Ok(())
}
