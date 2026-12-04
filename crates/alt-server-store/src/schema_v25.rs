//! The data step of schema 25. Every browser account of the older schema becomes
//! an account with an id of its own. The text its credentials, grants and requests
//! were issued to stays what the account is called on the protocol: a client has
//! it saved beside its token, and receipts that were signed name it. The login
//! name is the one its owner signs in with, rewritten where the rule that names
//! now follow does not take it, or where another actor goes by the same text:
//! from here on one text names one of them. A session that was open stays open.

use crate::account::{OPERATOR, login_name, migrated_name, new_id, unused};
use crate::database::Transaction;
use crate::store::{integer, now};
use crate::{Error, Jsonb, Result};
use std::collections::BTreeSet;

fn texts(tx: &mut Transaction<'_>, sql: &str) -> Result<BTreeSet<String>> {
    Ok(tx.query(sql, &[])?.iter().map(|row| row.get(0)).collect())
}

/// What the audit says the operator did, nobody with a token did: a token that
/// was issued to the name the audit keeps for the operator ends here, and an
/// account of that actor is not taken over.
fn the_name_of_the_operator(tx: &mut Transaction<'_>, time: i64) -> Result<()> {
    let account = "SELECT EXISTS(SELECT 1 FROM alt_web_accounts WHERE actor_id=$1)";
    if tx.query_one(account, &[&OPERATOR])?.get(0) {
        return Err(Error::Precondition(
            "a browser account of the actor local-operator: the audit keeps that name for the operator, and no account goes by it",
        ));
    }
    let revoked = tx.execute(
        "UPDATE alt_credentials SET revoked=true,revoked_at=COALESCE(revoked_at,$2) WHERE actor_id=$1 AND NOT revoked",
        &[&OPERATOR, &time],
    )?;
    if revoked > 0 {
        let details = Jsonb(alt_json::json!({"credentials":revoked,"schema":25}));
        crate::browser::audit_details(
            tx,
            OPERATOR,
            crate::audited::CREDENTIAL_OPERATOR_NAME,
            OPERATOR,
            &details,
        )?;
    }
    Ok(())
}

/// Runs inside the migration transaction, between the two halves of the version:
/// the new tables are there, and the old ones are not yet gone.
pub(crate) fn accounts(tx: &mut Transaction<'_>) -> Result<()> {
    let time = integer(now(tx)?)?;
    the_name_of_the_operator(tx, time)?;
    let rows = tx.query(
        "SELECT actor_id,login_name,display_name,password_hash,administrator,disabled,generation FROM alt_web_accounts ORDER BY actor_id COLLATE \"C\"",
        &[],
    )?;
    let reserved = texts(tx, "SELECT name FROM alt_reserved_names")?;
    // Every text a token or a grant was issued to, as far back as the instance
    // remembers: the credentials and grants there are, and what the two audits
    // say acted or was issued a token, whose credentials may be long removed.
    tx.execute(
        "INSERT INTO alt_issued_actors(actor_id,first_at) SELECT actor_id,$1 FROM (SELECT actor_id FROM alt_credentials UNION SELECT actor_id FROM alt_grants UNION SELECT actor_id FROM alt_review_grants UNION SELECT actor_id FROM alt_audit UNION SELECT actor_id FROM alt_instance_audit UNION SELECT subject_id FROM alt_instance_audit WHERE action IN ('credential.issue','instance.bootstrap','credential.operator_recovery')) known WHERE actor_id<>$2",
        &[&time, &OPERATOR],
    )?;
    // every text an account is called on the protocol, or a token or a grant was issued to
    let actors = texts(
        tx,
        "SELECT actor_id FROM alt_web_accounts UNION SELECT actor_id FROM alt_issued_actors",
    )?;
    // A login name the rule takes stays what it is, unless another actor goes
    // by it: only the others are rewritten, around the ones that stay. A name
    // that comes out of the rewriting is not one nobody is given either.
    let kept = |row: &alt_pg::Row| {
        let (actor, login): (&str, &str) = (row.get(0), row.get(1));
        login_name(login).is_ok() && (login == actor || !actors.contains(login))
    };
    let mut taken: BTreeSet<String> =
        (rows.iter().filter(|row| kept(row)).map(|row| row.get(1))).collect();
    for row in rows {
        let (actor, login): (String, String) = (row.get(0), row.get(1));
        let name = match kept(&row) {
            true => login.clone(),
            false => {
                let name = unused(&migrated_name(&login), |name| {
                    taken.contains(name)
                        || reserved.contains(name)
                        || (name != actor && actors.contains(name))
                });
                taken.insert(name.clone());
                name
            }
        };
        let display_name: String = row.get(2);
        let hash: String = row.get(3);
        let state = if row.get(5) { "disabled" } else { "active" };
        let id = new_id()?;
        tx.execute(
            "INSERT INTO alt_accounts(id,actor_id,kind,state,administrator,generation,created_at) VALUES($1,$2,'human',$3,$4,$5,$6)",
            &[&id, &actor, &state, &row.get::<_, bool>(4), &row.get::<_, i64>(6), &time],
        )?;
        tx.execute(
            "INSERT INTO alt_account_profiles(account,display_name) VALUES($1,$2)",
            &[&id, &display_name],
        )?;
        if !crate::account::names::taken(tx, &name, &id, time)? {
            return Err(Error::Integrity("two accounts of one login name"));
        }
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
