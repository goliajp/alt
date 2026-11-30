//! The addresses of the account of a session, as the account changes them
//! itself. One it adds is not verified: that is said by a link sent to the
//! address, or on an instance that sends none by an administrator.
use super::Asking;
use crate::account::emails::{Digest, attribution};
use crate::account::{Account, AccountEmail, Changing, email_address, record};
use crate::browser::audit_details;
use crate::database::Transaction;
use crate::{Credential, Error, Jsonb, Result, Store};
use alt_browser_auth::PublicOrigin;

/// how often an account switches whether one address counts for it within [`SWITCHED_WITHIN_MS`]
pub const SWITCHES: i64 = 4;
pub const SWITCHED_WITHIN_MS: i64 = 24 * 60 * 60 * 1000;

/// Fails where the account `id` switched the address that `digests` name,
/// under whatever key the facts of earlier switches named it, [`SWITCHES`]
/// times within [`SWITCHED_WITHIN_MS`], with how long until it may again.
fn switched_seldom(tx: &mut Transaction<'_>, id: &str, digests: &[String]) -> Result<()> {
    let earlier = tx.query_opt(
        "SELECT occurred_at FROM alt_account_events WHERE account=$1 AND event='email.attributes_commits_changed' AND details->>'email'=ANY($2) ORDER BY sequence DESC OFFSET $3 LIMIT 1",
        &[&id, &digests, &(SWITCHES - 1)],
    )?;
    let time = crate::store::integer(crate::store::now(tx)?)?;
    match earlier.map(|row| row.get::<_, i64>(0) + SWITCHED_WITHIN_MS - time) {
        Some(left) if left > 0 => Err(Error::Attempts(left as u64)),
        _ => Ok(()),
    }
}

impl Store {
    /// every address of the account of the session, with what each is marked
    pub fn own_emails(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
    ) -> Result<Vec<AccountEmail>> {
        let (mut tx, _, id) = self.own(credential, origin, Asking::Reading)?;
        let emails = crate::account::emails_of(&mut tx, &id)?;
        tx.commit()?;
        Ok(emails)
    }
    pub fn add_own_email(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        email: &str,
    ) -> Result<Account> {
        self.email_added(Changing::Own(credential, origin), email, false)
    }
    pub fn set_own_primary_email(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        email: &str,
    ) -> Result<Account> {
        self.primary_email_set(Changing::Own(credential, origin), email)
    }
    pub fn set_own_public_email(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        email: Option<&str>,
    ) -> Result<Account> {
        self.public_email_set(Changing::Own(credential, origin), email)
    }
    /// Whether commits by this verified address count as the account's.
    /// While it is switched off none does, whenever it says it was signed;
    /// switched on again, all do as before. Every time it is switched is a
    /// fact of the address for good, read with every page that shows a
    /// commit by it, and so an address is switched [`SWITCHES`] times in a
    /// day and no more.
    pub fn set_own_email_attributes_commits(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        email: &str,
        attributes_commits: bool,
    ) -> Result<Account> {
        let email = email_address(email)?;
        let (mut tx, doer, id, keys) = self.email_change(Changing::Own(credential, origin))?;
        let row = tx.query_opt(
            "UPDATE alt_account_emails SET attributes_commits=$3 WHERE account=$1 AND email=$2 AND attributes_commits<>$3 RETURNING email_digest,digest_key,verified_at IS NOT NULL",
            &[&id, &email, &attributes_commits],
        )?;
        let Some(row) = row else {
            let there = "SELECT 1 FROM alt_account_emails WHERE account=$1 AND email=$2";
            (tx.query_opt(there, &[&id, &email])?)
                .ok_or(Error::Precondition("no such address of this account"))?;
            return crate::account::current(&mut tx, &id);
        };
        let of = Digest(row.get(1), row.get(0));
        switched_seldom(&mut tx, &id, &keys.digests(&email).1)?;
        // an address nobody verified never counted, whatever it is marked
        if row.get(2) {
            let event = if attributes_commits { "began" } else { "ended" };
            attribution(&mut tx, &of, &id, event)?;
        }
        let details =
            alt_json::json!({"email":of.1,"key":of.0,"attributes_commits":attributes_commits});
        record(
            &mut tx,
            &id,
            "email.attributes_commits_changed",
            &doer.fact,
            details.clone(),
        )?;
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::ACCOUNT_EMAIL_ATTRIBUTES_COMMITS,
            &id,
            &Jsonb(details),
        )?;
        let account = crate::account::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
    /// An address goes from the account; its primary one does not. What the
    /// address counted for until now stays in the facts. It is kept from every
    /// other account from then on, unless `release` lets it go: then whoever
    /// verifies it next has it.
    pub fn remove_own_email(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        email: &str,
        release: bool,
    ) -> Result<Account> {
        let email = email_address(email)?;
        let (mut tx, doer, id, _) = self.email_change(Changing::Own(credential, origin))?;
        let row = tx.query_opt(
            "SELECT email_digest,digest_key,verified_at IS NOT NULL,is_primary,is_public FROM alt_account_emails WHERE account=$1 AND email=$2 FOR UPDATE",
            &[&id, &email],
        )?;
        let row = row.ok_or(Error::Precondition("no such address of this account"))?;
        if row.get(3) {
            return Err(Error::Precondition(
                "the primary address stays: make another address the primary one first",
            ));
        }
        tx.execute(
            "DELETE FROM alt_account_emails WHERE account=$1 AND email=$2",
            &[&id, &email],
        )?;
        let of = Digest(row.get(1), row.get(0));
        let verified: bool = row.get(2);
        if verified {
            // Its last fact says that it ended with this account, whether or
            // not it counted until now: that is what keeps it from the others.
            let last = "SELECT event FROM alt_email_attribution_events WHERE email_digest=$1 AND digest_key=$2 AND account=$3 ORDER BY sequence DESC LIMIT 1";
            let last: Option<String> =
                (tx.query_opt(last, &[&of.1, &of.0, &id])?).map(|row| row.get(0));
            if last.as_deref() != Some("ended") {
                attribution(&mut tx, &of, &id, "ended")?;
            }
            if release {
                attribution(&mut tx, &of, &id, "released")?;
            }
        }
        let details = alt_json::json!({"email":of.1,"key":of.0,"why":"removed","was_public":row.get::<_, bool>(4),"released":verified && release});
        record(&mut tx, &id, "email.removed", &doer.fact, details.clone())?;
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::ACCOUNT_EMAIL_REMOVE,
            &id,
            &Jsonb(details),
        )?;
        let account = crate::account::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
}
