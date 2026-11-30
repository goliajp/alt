//! An address of an account becomes a verified one.
use super::emails::{Digest, attribution};
use super::{Actor, Doer, EmailKeys, record};
use crate::browser::audit_details;
use crate::database::Transaction;
use crate::store::{integer, now};
use crate::{Error, Jsonb, Result};

/// The address `email` of `account` is verified from now on, on the word of
/// `doer`: it is this account's and no other's, and what other accounts had of
/// it, unverified, goes. The first verified address of an account is its
/// primary one.
pub(crate) fn verified(
    tx: &mut Transaction<'_>,
    doer: &Doer,
    keys: &EmailKeys,
    account: &str,
    email: &str,
) -> Result<()> {
    // whoever verifies this address for another account waits here, and then
    // finds it verified
    let rows = tx.query(
        "SELECT account,verified_at IS NOT NULL FROM alt_account_emails WHERE email=$1 ORDER BY account FOR UPDATE",
        &[&email],
    )?;
    if (rows.iter()).any(|row| row.get::<_, bool>(1) && row.get::<_, &str>(0) != account) {
        return Err(Error::Precondition(
            "address is verified by another account",
        ));
    }
    // An address that is on no account may still be kept for the one it was
    // on, under whichever key it was digested then.
    let (numbers, digests) = keys.digests(email);
    let held = "SELECT e.account<>$3 AND e.event<>'released' FROM alt_email_attribution_events e JOIN unnest($1::integer[],$2::text[]) AS k(key,digest) ON e.digest_key=k.key AND e.email_digest=k.digest ORDER BY e.sequence DESC LIMIT 1";
    if (tx.query_opt(held, &[&numbers, &digests, &account])?).is_some_and(|row| row.get(0)) {
        return Err(Error::Precondition(
            "address is held by the account it was removed from",
        ));
    }
    let time = integer(now(tx)?)?;
    let row = tx.query_opt(
        "UPDATE alt_account_emails SET verified_at=$3 WHERE email=$1 AND account=$2 AND verified_at IS NULL RETURNING attributes_commits,digest_key,email_digest",
        &[&email, &account, &time],
    )?;
    let row = row.ok_or(Error::Precondition("no unverified address of this account"))?;
    let of = Digest(row.get(1), row.get(2));
    let by = if doer.operator {
        "operator"
    } else {
        "administrator"
    };
    let details = alt_json::json!({"email":of.1,"key":of.0,"by":by});
    record(tx, account, "email.verified", &doer.fact, details.clone())?;
    audit_details(
        tx,
        &doer.audit,
        crate::audited::ACCOUNT_EMAIL_VERIFY,
        account,
        &Jsonb(details),
    )?;
    if row.get(0) {
        attribution(tx, &of, account, "began")?;
    }
    let others = tx.query(
        "DELETE FROM alt_account_emails WHERE email=$1 AND account<>$2 RETURNING account,email_digest,digest_key",
        &[&email, &account],
    )?;
    for other in others {
        let details = alt_json::json!({"email":other.get::<_, String>(1),"key":other.get::<_, i32>(2),"why":"verified_elsewhere"});
        record(tx, other.get(0), "email.removed", &Actor::Server, details)?;
    }
    let primary = "SELECT EXISTS(SELECT 1 FROM alt_account_emails WHERE account=$1 AND is_primary)";
    if !tx.query_one(primary, &[&account])?.get::<_, bool>(0) {
        tx.execute(
            "UPDATE alt_account_emails SET is_primary=true WHERE email=$1 AND account=$2",
            &[&email, &account],
        )?;
        let details =
            alt_json::json!({"email":of.1,"key":of.0,"previous":null,"previous_key":null});
        record(tx, account, "email.primary_changed", &doer.fact, details)?;
    }
    Ok(())
}
