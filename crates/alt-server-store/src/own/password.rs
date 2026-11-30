//! An account changes its own password.
use super::Asking;
use super::confirm::unchanged;
use crate::account::record;
use crate::browser::{PasswordProof, audit_details, binding};
use crate::store::{instance, integer, now};
use crate::{Credential, Error, Jsonb, Result, Store};
use alt_browser_auth::{PublicOrigin, password_hash};

impl Store {
    /// The password of the account of the session is `new` from now on. Whoever
    /// asks proved to be the account: by the password it had, which `proof` is
    /// of, or a while ago at most. Every other session of the account ends,
    /// and this one stays. The tokens of the account are left as they are:
    /// each was issued for a use of its own, with an end of its own, and is
    /// revoked where it is listed; a password that was changed says nothing of
    /// them, and the client that holds one would stop working for no reason
    /// it could tell.
    pub fn change_own_password(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        proof: Option<&PasswordProof>,
        new: &str,
    ) -> Result<()> {
        {
            // whoever may not ask is refused before the hashing is paid for
            let asking = match proof {
                Some(_) => Asking::Reading,
                None => Asking::Confirmed,
            };
            let (mut tx, _, id) = self.own(credential, origin, asking)?;
            often(&mut tx, &id)?;
            tx.commit()?;
        }
        let hash = password_hash(new).map_err(|_| {
            Error::Precondition("password: 12 characters at least, and 1024 bytes at most")
        })?;
        let mut tx = self.client.transaction()?;
        crate::account::committed(&mut tx)?;
        // Sessions end here, which revokes their credentials. The row of the
        // instance is taken before them, as wherever credentials are revoked:
        // a request under way has it shared, and is waited for.
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        let id = super::session_account(&mut tx, credential)?;
        crate::account::locked(&mut tx, &[&id])?;
        let asking = match proof {
            Some(_) => Asking::Reading,
            None => Asking::Confirmed,
        };
        let doer = super::doer(&mut tx, &self.spec, credential, &id, asking)?;
        // counted again with the account held: of two changes asked for at
        // once, each was let through above before the other was written
        often(&mut tx, &id)?;
        if let Some(proof) = proof {
            unchanged(&mut tx, &id, proof)?;
        }
        let time = integer(now(&mut tx)?)?;
        let set = tx.execute(
            "UPDATE alt_account_passwords SET hash=$2,set_at=$3 WHERE account=$1",
            &[&id, &hash, &time],
        )?;
        if set != 1 {
            return Err(Error::Precondition(
                "this account does not sign in with a password",
            ));
        }
        let ended = tx.execute(
            "UPDATE alt_credentials SET revoked=true,revoked_at=COALESCE(revoked_at,$3) WHERE NOT revoked AND token_digest IN (SELECT token_digest FROM alt_web_sessions WHERE account=$1 AND token_digest<>$2)",
            &[&id, &credential.digest, &time],
        )?;
        // whoever changed the password proved to be the account just now
        tx.execute(
            "UPDATE alt_web_sessions SET confirmed_at=$2 WHERE token_digest=$1",
            &[&credential.digest, &time],
        )?;
        let details =
            alt_json::json!({"by":"self","other_sessions_ended":ended,"credentials_revoked":false});
        record(&mut tx, &id, "password.set", &doer.fact, details.clone())?;
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::ACCOUNT_PASSWORD_CHANGE,
            &id,
            &Jsonb(details),
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
}

/// how often an account changes its own password within [`CHANGED_WITHIN_MS`]
pub const PASSWORD_CHANGES: i64 = 5;
pub const CHANGED_WITHIN_MS: i64 = 60 * 60 * 1000;

/// Refuses one more change where the account changed its own password
/// [`PASSWORD_CHANGES`] times within the hour, with how long until it may:
/// each change costs the hashing a sign-in waits for, and a session that
/// proved itself a while ago is asked for nothing else. The facts of the
/// account are what is counted.
fn often(tx: &mut crate::database::Transaction<'_>, account: &str) -> Result<()> {
    let time = integer(now(tx)?)?;
    let earlier = tx.query_opt(
        "SELECT occurred_at FROM alt_account_events WHERE account=$1 AND event='password.set' AND details->>'by'='self' ORDER BY sequence DESC OFFSET $2 LIMIT 1",
        &[&account, &(PASSWORD_CHANGES - 1)],
    )?;
    match earlier.map(|row| row.get::<_, i64>(0) + CHANGED_WITHIN_MS - time) {
        Some(left) if left > 0 => Err(Error::Attempts(left as u64)),
        _ => Ok(()),
    }
}
