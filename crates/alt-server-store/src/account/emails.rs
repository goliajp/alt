//! The addresses of an account. The facts name an address by its digest alone,
//! with the number of the key the digest was made with.
use super::verified::verified;
use super::{
    Account, Authority, Changing, Doer, EmailKeys, doer, email_address, find, locked, record,
};
use crate::browser::audit_details;
use crate::database::Transaction;
use crate::store::{instance, integer, now};
use crate::{Error, Jsonb, Result, Store};

/// How many addresses of one account wait to be verified at once. Each is a
/// row, a fact and a line of what an administrator is to look through.
pub const UNVERIFIED_EMAILS: i64 = 5;

/// what a fact names an address by: its digest, and the key that made it
pub(crate) struct Digest(pub(crate) i32, pub(crate) String);

/// one more fact about whose commits an address counts as
pub(crate) fn attribution(
    tx: &mut Transaction<'_>,
    of: &Digest,
    account: &str,
    event: &str,
) -> Result<()> {
    let time = integer(now(tx)?)?;
    tx.execute(
        "INSERT INTO alt_email_attribution_events(email_digest,digest_key,account,event,occurred_at,recorded_at) VALUES($1,$2,$3,$4,$5,$5)",
        &[&of.1, &of.0, &account, &event, &time],
    )?;
    Ok(())
}

impl Store {
    /// What every change of the addresses of an account begins with. It locks
    /// that account and not the instance: the requests of everyone else go on.
    /// The account is locked before the credential of whoever asks is checked,
    /// together with the account of that credential: checked first, the
    /// credential would hold its own account shared, and two changes of each
    /// other's accounts, or two of one's own, would wait for each other.
    pub(crate) fn email_change(
        &mut self,
        who: Changing<'_>,
    ) -> Result<(Transaction<'_>, Doer, String, EmailKeys)> {
        let keys = self.email_keys.keys()?.clone();
        let (by, reference) = match who {
            Changing::Of(by, reference) => (by, reference),
            Changing::Own(credential, origin) => {
                let asking = crate::own::Asking::ChangingConfirmed;
                let (mut tx, doer, id) = self.own(credential, origin, asking)?;
                keys.registered(&mut tx)?;
                return Ok((tx, doer, id, keys));
            }
        };
        // Whoever asks is held to what they may do before any account is
        // looked for or locked: one that may not is told nothing of whether
        // an account is there. It is asked again below, with the accounts
        // locked, which is the answer that counts.
        if let Authority::Administrator(_) = by {
            let mut asked = self.client.transaction()?;
            instance(&mut asked, &self.spec, &self.signing_key)?;
            doer(&mut asked, &self.spec, by)?;
            asked.commit()?;
        }
        let mut tx = self.client.transaction()?;
        super::committed(&mut tx)?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let id = find(&mut tx, reference)?;
        let own = match by {
            Authority::Administrator(credential) => tx.query_opt(
                "SELECT a.id FROM alt_credentials c JOIN alt_accounts a ON a.actor_id=c.actor_id WHERE c.token_digest=$1",
                &[&credential.digest],
            )?,
            Authority::Operator => None,
        };
        let own: Option<String> = own.map(|row| row.get(0));
        let both: Vec<&str> = [Some(id.as_str()), own.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        locked(&mut tx, &both)?;
        let doer = doer(&mut tx, &self.spec, by)?;
        super::open(&mut tx, &id)?;
        keys.registered(&mut tx)?;
        Ok((tx, doer, id, keys))
    }
    /// One more address of an account, verified on the word of `by` where
    /// `verify` says so. Unverified, it is added whoever else has the same
    /// address, and the answer does not say whether anyone has.
    pub fn add_account_email(
        &mut self,
        by: Authority<'_>,
        reference: &str,
        email: &str,
        verify: bool,
    ) -> Result<Account> {
        self.email_added(Changing::Of(by, reference), email, verify)
    }
    pub(crate) fn email_added(
        &mut self,
        who: Changing<'_>,
        email: &str,
        verify: bool,
    ) -> Result<Account> {
        let email = email_address(email)?;
        let (mut tx, doer, id, keys) = self.email_change(who)?;
        let (key, digest) = keys.digest(&email);
        let time = integer(now(&mut tx)?)?;
        // the account is locked: no other request of it adds one meanwhile
        let waiting =
            "SELECT count(*) FROM alt_account_emails WHERE account=$1 AND verified_at IS NULL";
        if !verify && tx.query_one(waiting, &[&id])?.get::<_, i64>(0) >= UNVERIFIED_EMAILS {
            return Err(Error::Precondition(
                "five addresses of this account wait to be verified: no more is added until one is verified or removed",
            ));
        }
        if tx.execute(
            "INSERT INTO alt_account_emails(account,email,email_digest,digest_key,added_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(account,email) DO NOTHING",
            &[&id, &email, &digest, &key, &time],
        )? != 1
        {
            return Err(Error::Precondition(
                "address is already on this account",
            ));
        }
        let details = alt_json::json!({"email":digest,"key":key});
        record(&mut tx, &id, "email.added", &doer.fact, details.clone())?;
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::ACCOUNT_EMAIL_ADD,
            &id,
            &Jsonb(details),
        )?;
        if verify {
            verified(&mut tx, &doer, &keys, &id, &email)?;
        }
        let account = super::read::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
    /// An address of the account that nobody clicked a link for counts as
    /// verified, on the word of `by`; the fact says whose word it was.
    pub fn verify_account_email(
        &mut self,
        by: Authority<'_>,
        reference: &str,
        email: &str,
    ) -> Result<Account> {
        let email = email_address(email)?;
        let (mut tx, doer, id, keys) = self.email_change(Changing::Of(by, reference))?;
        verified(&mut tx, &doer, &keys, &id, &email)?;
        let account = super::read::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
    /// Another verified address of the account becomes its primary one.
    pub fn set_primary_email(
        &mut self,
        by: Authority<'_>,
        reference: &str,
        email: &str,
    ) -> Result<Account> {
        self.primary_email_set(Changing::Of(by, reference), email)
    }
    pub(crate) fn primary_email_set(&mut self, who: Changing<'_>, email: &str) -> Result<Account> {
        let email = email_address(email)?;
        let (mut tx, doer, id, _) = self.email_change(who)?;
        let previous = tx.query_opt(
            "UPDATE alt_account_emails SET is_primary=false WHERE account=$1 AND is_primary AND email<>$2 RETURNING email_digest,digest_key",
            &[&id, &email],
        )?;
        // the primary address made the primary one again is no change, and no fact
        let already =
            "SELECT 1 FROM alt_account_emails WHERE account=$1 AND email=$2 AND is_primary";
        if previous.is_none() && tx.query_opt(already, &[&id, &email])?.is_some() {
            return super::read::current(&mut tx, &id);
        }
        let now = tx.query_opt(
            "UPDATE alt_account_emails SET is_primary=true WHERE email=$1 AND account=$2 AND verified_at IS NOT NULL RETURNING email_digest,digest_key",
            &[&email, &id],
        )?;
        let now = now.ok_or(Error::Precondition("no verified address of this account"))?;
        let details = marked(Some(&now), previous.as_ref());
        record(
            &mut tx,
            &id,
            "email.primary_changed",
            &doer.fact,
            details.clone(),
        )?;
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::ACCOUNT_EMAIL_PRIMARY,
            &id,
            &Jsonb(details),
        )?;
        let account = super::read::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
    /// The verified address the account shows to everyone, or none.
    pub fn set_public_email(
        &mut self,
        by: Authority<'_>,
        reference: &str,
        email: Option<&str>,
    ) -> Result<Account> {
        self.public_email_set(Changing::Of(by, reference), email)
    }
    pub(crate) fn public_email_set(
        &mut self,
        who: Changing<'_>,
        email: Option<&str>,
    ) -> Result<Account> {
        let email = email.map(email_address).transpose()?;
        let (mut tx, doer, id, _) = self.email_change(who)?;
        let previous = tx.query_opt(
            "UPDATE alt_account_emails SET is_public=false WHERE account=$1 AND is_public AND email IS DISTINCT FROM $2 RETURNING email_digest,digest_key",
            &[&id, &email],
        )?;
        // what the account shows already, or none where it shows none, is no change
        let shown = "SELECT email FROM alt_account_emails WHERE account=$1 AND is_public";
        let shown: Option<String> = tx.query_opt(shown, &[&id])?.map(|row| row.get(0));
        if previous.is_none() && shown == email {
            return super::read::current(&mut tx, &id);
        }
        let now = match &email {
            Some(email) => {
                let now = tx.query_opt(
                    "UPDATE alt_account_emails SET is_public=true WHERE email=$1 AND account=$2 AND verified_at IS NOT NULL RETURNING email_digest,digest_key",
                    &[email, &id],
                )?;
                Some(now.ok_or(Error::Precondition("no verified address of this account"))?)
            }
            None => None,
        };
        let details = marked(now.as_ref(), previous.as_ref());
        record(
            &mut tx,
            &id,
            "email.public_changed",
            &doer.fact,
            details.clone(),
        )?;
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::ACCOUNT_EMAIL_PUBLIC,
            &id,
            &Jsonb(details),
        )?;
        let account = super::read::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
}

/// What a fact says of a mark that passed from one address to another: each
/// by the digest its row has and the key of that digest, or by nothing.
fn marked(now: Option<&alt_pg::Row>, previous: Option<&alt_pg::Row>) -> alt_json::Value {
    let digest = |row: Option<&alt_pg::Row>| row.map(|row| row.get::<_, String>(0));
    let key = |row: Option<&alt_pg::Row>| row.map(|row| row.get::<_, i32>(1));
    alt_json::json!({"email":digest(now),"key":key(now),"previous":digest(previous),"previous_key":key(previous)})
}
