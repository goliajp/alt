//! The addresses of an account. The facts name an address by its digest alone,
//! with the number of the key the digest was made with.
use super::{
    Account, Actor, Authority, Doer, EmailKeys, doer, email_address, find, locked, record,
};
use crate::browser::audit_details;
use crate::database::Transaction;
use crate::store::{instance, integer, now};
use crate::{Error, Jsonb, Result, Store};

/// how long an address that nobody verified stays on the account that added it
pub const UNVERIFIED_EMAIL_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// what a fact names an address by: its digest, and the key that made it
struct Digest(i32, String);

/// one more fact about whose commits an address counts as
fn attribution(tx: &mut Transaction<'_>, of: &Digest, account: &str, event: &str) -> Result<()> {
    let time = integer(now(tx)?)?;
    tx.execute(
        "INSERT INTO alt_email_attribution_events(email_digest,digest_key,account,event,occurred_at,recorded_at) VALUES($1,$2,$3,$4,$5,$5)",
        &[&of.1, &of.0, &account, &event, &time],
    )?;
    Ok(())
}

/// The address `email` of `account` is verified from now on, on the word of
/// `doer`: it is this account's and no other's, and what other accounts had of
/// it, unverified, goes. The first verified address of an account is its
/// primary one.
fn verified(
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
        "UPDATE alt_account_emails SET verified_at=$3 WHERE email=$1 AND account=$2 AND verified_at IS NULL RETURNING attributes,digest_key,email_digest",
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
        "account.email_verify",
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

/// Removes up to `limit` addresses nobody verified that were added at `before`
/// or earlier, with a fact for each: how many went.
pub(crate) fn unverified_over(tx: &mut Transaction<'_>, before: i64, limit: i64) -> Result<u64> {
    let time = integer(now(tx)?)?;
    // one that is being verified right now is left to whoever verifies it
    let gone = tx.query_one(
        "WITH gone AS (DELETE FROM alt_account_emails WHERE (account,email) IN (SELECT account,email FROM alt_account_emails WHERE verified_at IS NULL AND added_at<=$1 ORDER BY added_at LIMIT $2 FOR UPDATE SKIP LOCKED) RETURNING account,email_digest,digest_key), told AS (INSERT INTO alt_account_events(account,event,actor_kind,details,occurred_at,recorded_at) SELECT account,'email.removed','server',jsonb_build_object('email',email_digest,'key',digest_key,'why','unverified_too_long'),$3,$3 FROM gone) SELECT count(*) FROM gone",
        &[&before, &limit, &time],
    )?;
    crate::store::unsigned(gone.get(0))
}

impl Store {
    /// What every change of the addresses of an account begins with. It locks
    /// that account and not the instance: the requests of everyone else go on.
    /// The account is locked before the credential of whoever asks is checked,
    /// together with the account of that credential: checked first, the
    /// credential would hold its own account shared, and two changes of each
    /// other's accounts, or two of one's own, would wait for each other.
    fn email_change(
        &mut self,
        by: Authority<'_>,
        reference: &str,
    ) -> Result<(Transaction<'_>, Doer, String, EmailKeys)> {
        let keys = self.email_keys.clone().ok_or(Error::Precondition(
            "this instance has no email key: make one and name it as email_key_file in the configuration",
        ))?;
        let mut tx = self.client.transaction()?;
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
        let open = "SELECT merged_into IS NULL AND closed_at IS NULL FROM alt_accounts WHERE id=$1";
        if !tx.query_one(open, &[&id])?.get::<_, bool>(0) {
            return Err(Error::Precondition("account is merged or closed"));
        }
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
        let email = email_address(email)?;
        let (mut tx, doer, id, keys) = self.email_change(by, reference)?;
        let (key, digest) = keys.digest(&email);
        let time = integer(now(&mut tx)?)?;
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
            "account.email_add",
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
        let (mut tx, doer, id, keys) = self.email_change(by, reference)?;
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
        let email = email_address(email)?;
        let (mut tx, doer, id, _) = self.email_change(by, reference)?;
        let previous = tx.query_opt(
            "UPDATE alt_account_emails SET is_primary=false WHERE account=$1 AND is_primary AND email<>$2 RETURNING email_digest,digest_key",
            &[&id, &email],
        )?;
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
            "account.email_primary",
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
        let email = email.map(email_address).transpose()?;
        let (mut tx, doer, id, _) = self.email_change(by, reference)?;
        let previous = tx.query_opt(
            "UPDATE alt_account_emails SET is_public=false WHERE account=$1 AND is_public AND email IS DISTINCT FROM $2 RETURNING email_digest,digest_key",
            &[&id, &email],
        )?;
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
            "account.email_public",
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
