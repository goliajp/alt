//! A key the addresses were digested with that is gone for good: the instance
//! is told so, and goes on with another.
use super::{Actor, EmailKeys, OPERATOR, committed, record};
use crate::browser::audit_details;
use crate::database::Transaction;
use crate::store::{instance, integer, now, unsigned};
use crate::{Error, Jsonb, Result, Store};

/// what telling an instance that a key is lost came to
#[derive(Clone, Debug, PartialEq, Eq, alt_json::ToJson)]
pub struct LostEmailKey {
    pub key: u32,
    /// the key the addresses are digested with from now on
    pub digested_with: u32,
    /// addresses of accounts that were digested anew
    pub addresses: u64,
    /// Facts of addresses no account has any more, which nothing finds from
    /// now on: an address among them is no longer kept for the account it was
    /// removed from, and a commit by it is no longer counted as that account's.
    pub history_unmatched: u64,
}

impl Store {
    /// The operator says the key of the number `key` is gone for good. The
    /// key file of the store, which no longer has it, is taken from then on:
    /// every address an account has is digested anew with the newest key of
    /// the file, with a fact that names both digests, and what was digested
    /// with the lost key and has no address left stays as it is. Said twice,
    /// it is done once.
    pub fn email_key_lost(&mut self, key: u32) -> Result<LostEmailKey> {
        if self.spec.deployment_mode != alt_remote_protocol::DeploymentMode::SelfHosted {
            return Err(Error::Unauthorized);
        }
        let keys = self.email_keys.keys()?.clone();
        let number = i32::try_from(key).map_err(|_| Error::Precondition("email key number"))?;
        let mut tx = self.client.transaction()?;
        committed(&mut tx)?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let found =
            "SELECT proof,lost_at IS NOT NULL FROM alt_email_digest_keys WHERE id=$1 FOR UPDATE";
        let found = (tx.query_opt(found, &[&number])?).ok_or(Error::Precondition(
            "no address of this instance was digested with a key of this number",
        ))?;
        let already: bool = found.get(1);
        if !already && keys.holds(number, found.get(0)) {
            return Err(Error::Precondition(
                "the email key file holds this key: it is not lost",
            ));
        }
        let (current, _) = keys.digest("");
        if current <= number {
            return Err(Error::Precondition(
                "the email key file needs a key of a number above the lost one: make it with secret email-key --number",
            ));
        }
        let time = integer(now(&mut tx)?)?;
        tx.execute(
            "UPDATE alt_email_digest_keys SET lost_at=$2 WHERE id=$1 AND lost_at IS NULL",
            &[&number, &time],
        )?;
        keys.registered(&mut tx)?;
        let digests = digested_anew(&mut tx, &keys, number, time)?;
        let unmatched = "SELECT count(*) FROM alt_email_attribution_events WHERE digest_key=$1 AND NOT email_digest=ANY($2)";
        let unmatched = unsigned(tx.query_one(unmatched, &[&number, &digests])?.get(0))?;
        let told = LostEmailKey {
            key,
            digested_with: current as u32,
            addresses: digests.len() as u64,
            history_unmatched: unmatched,
        };
        if !already {
            audit_details(
                &mut tx,
                OPERATOR,
                crate::audited::EMAIL_KEY_LOST,
                &key.to_string(),
                &Jsonb(alt_json::to_value(&told)?),
            )?;
        }
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(told)
    }
}

/// Digests every address an account has under the key `lost` with the newest
/// key of `keys`, with a fact for each that names both digests: the digests
/// they had before.
fn digested_anew(
    tx: &mut Transaction<'_>,
    keys: &EmailKeys,
    lost: i32,
    time: i64,
) -> Result<Vec<String>> {
    let rows = tx.query(
        "SELECT account,email,email_digest,verified_at IS NOT NULL AND attributes_commits FROM alt_account_emails WHERE digest_key=$1 ORDER BY account,email FOR UPDATE",
        &[&lost],
    )?;
    for row in &rows {
        let (account, email): (String, String) = (row.get(0), row.get(1));
        let before: String = row.get(2);
        let (current, digest) = keys.digest(&email);
        tx.execute(
            "UPDATE alt_account_emails SET email_digest=$3,digest_key=$4 WHERE account=$1 AND email=$2",
            &[&account, &email, &digest, &current],
        )?;
        let details = alt_json::json!({"email":digest,"key":current,"previous":before,"previous_key":lost,"why":"key_lost"});
        record(
            tx,
            &account,
            "email.digest_changed",
            &Actor::Operator,
            details,
        )?;
        if row.get(3) {
            // it counts as the account's since it began to under the lost key
            tx.execute(
                "INSERT INTO alt_email_attribution_events(email_digest,digest_key,account,event,occurred_at,recorded_at) SELECT $1,$2,$3,'began',COALESCE((SELECT e.occurred_at FROM alt_email_attribution_events e WHERE e.email_digest=$4 AND e.digest_key=$5 AND e.account=$3 AND e.event='began' ORDER BY e.sequence DESC LIMIT 1),$6),$6",
                &[&digest, &current, &account, &before, &lost, &time],
            )?;
        }
    }
    Ok(rows.iter().map(|row| row.get(2)).collect())
}
