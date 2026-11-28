//! The addresses of an account. The facts name an address by its digest alone.
use super::{Account, Authority, Doer, doer, email_address, email_digest, record, resolve};
use crate::browser::audit_details;
use crate::database::Transaction;
use crate::store::{instance, integer, now};
use crate::{Error, Jsonb, Result, Store};

/// one more fact about whose commits an address counts as
fn attribution(tx: &mut Transaction<'_>, digest: &str, account: &str, event: &str) -> Result<()> {
    let time = integer(now(tx)?)?;
    tx.execute(
        "INSERT INTO alt_email_attribution_events(email_digest,account,event,occurred_at,recorded_at) VALUES($1,$2,$3,$4,$4)",
        &[&digest, &account, &event, &time],
    )?;
    Ok(())
}

/// The address `email` of `account` is verified from now on, on the word of
/// `doer`. The first verified address of an account is its primary one.
fn verified(
    tx: &mut Transaction<'_>,
    doer: &Doer,
    account: &str,
    (email, digest): (&str, &str),
) -> Result<()> {
    let time = integer(now(tx)?)?;
    let row = tx.query_opt(
        "UPDATE alt_account_emails SET verified_at=$3 WHERE email=$1 AND account=$2 AND verified_at IS NULL RETURNING attributes",
        &[&email, &account, &time],
    )?;
    let row = row.ok_or(Error::Precondition("no unverified address of this account"))?;
    let by = if doer.operator {
        "operator"
    } else {
        "administrator"
    };
    let details = alt_json::json!({"email":digest,"by":by});
    record(tx, account, "email.verified", &doer.fact, details.clone())?;
    audit_details(
        tx,
        &doer.audit,
        "account.email_verify",
        account,
        &Jsonb(details),
    )?;
    if row.get(0) {
        attribution(tx, digest, account, "began")?;
    }
    let primary = "SELECT EXISTS(SELECT 1 FROM alt_account_emails WHERE account=$1 AND is_primary)";
    if !tx.query_one(primary, &[&account])?.get::<_, bool>(0) {
        tx.execute(
            "UPDATE alt_account_emails SET is_primary=true WHERE email=$1",
            &[&email],
        )?;
        let details = alt_json::json!({"email":digest,"previous":null});
        record(tx, account, "email.primary_changed", &doer.fact, details)?;
    }
    Ok(())
}

impl Store {
    /// what every change of the addresses of an account begins with
    fn email_change(
        &mut self,
        by: Authority<'_>,
        reference: &str,
    ) -> Result<(Transaction<'_>, Doer, String)> {
        let mut tx = self.client.transaction()?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let doer = doer(&mut tx, &self.spec, by)?;
        let id = resolve(&mut tx, reference)?;
        let open = "SELECT merged_into IS NULL AND closed_at IS NULL FROM alt_accounts WHERE id=$1";
        if !tx.query_one(open, &[&id])?.get::<_, bool>(0) {
            return Err(Error::Precondition("account is merged or closed"));
        }
        Ok((tx, doer, id))
    }
    /// One more address of an account, verified on the word of `by` where
    /// `verified` says so. An address is of one account of the instance, and one
    /// that another account had is taken only once that account released it.
    pub fn add_account_email(
        &mut self,
        by: Authority<'_>,
        reference: &str,
        email: &str,
        verify: bool,
    ) -> Result<Account> {
        let email = email_address(email)?;
        let digest = email_digest(&self.signing_key, &email);
        let (mut tx, doer, id) = self.email_change(by, reference)?;
        let time = integer(now(&mut tx)?)?;
        if tx.execute(
            "INSERT INTO alt_account_emails(email,email_digest,account,added_at) VALUES($1,$2,$3,$4) ON CONFLICT(email) DO NOTHING",
            &[&email, &digest, &id, &time],
        )? != 1
        {
            return Err(Error::Precondition(
                "address already belongs to an account",
            ));
        }
        // an address that is on no account may still be kept for the one it was on
        let held = "SELECT account<>$2 AND event<>'released' FROM alt_email_attribution_events WHERE email_digest=$1 ORDER BY sequence DESC LIMIT 1";
        if (tx.query_opt(held, &[&digest, &id])?).is_some_and(|row| row.get(0)) {
            return Err(Error::Precondition(
                "address is held by the account it was removed from",
            ));
        }
        let details = alt_json::json!({"email":digest});
        record(&mut tx, &id, "email.added", &doer.fact, details.clone())?;
        audit_details(
            &mut tx,
            &doer.audit,
            "account.email_add",
            &id,
            &Jsonb(details),
        )?;
        if verify {
            verified(&mut tx, &doer, &id, (&email, &digest))?;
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
        let digest = email_digest(&self.signing_key, &email);
        let (mut tx, doer, id) = self.email_change(by, reference)?;
        verified(&mut tx, &doer, &id, (&email, &digest))?;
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
        let digest = email_digest(&self.signing_key, &email);
        let (mut tx, doer, id) = self.email_change(by, reference)?;
        let previous = tx.query_opt(
            "UPDATE alt_account_emails SET is_primary=false WHERE account=$1 AND is_primary AND email<>$2 RETURNING email_digest",
            &[&id, &email],
        )?;
        let previous: Option<String> = previous.map(|row| row.get(0));
        if tx.execute(
            "UPDATE alt_account_emails SET is_primary=true WHERE email=$1 AND account=$2 AND verified_at IS NOT NULL",
            &[&email, &id],
        )? != 1
        {
            return Err(Error::Precondition(
                "no verified address of this account",
            ));
        }
        let details = alt_json::json!({"email":digest,"previous":previous});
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
        let digest = (email.as_deref()).map(|email| email_digest(&self.signing_key, email));
        let (mut tx, doer, id) = self.email_change(by, reference)?;
        let previous = tx.query_opt(
            "UPDATE alt_account_emails SET is_public=false WHERE account=$1 AND is_public AND email IS DISTINCT FROM $2 RETURNING email_digest",
            &[&id, &email],
        )?;
        let previous: Option<String> = previous.map(|row| row.get(0));
        if let Some(email) = &email
            && tx.execute(
                "UPDATE alt_account_emails SET is_public=true WHERE email=$1 AND account=$2 AND verified_at IS NOT NULL",
                &[email, &id],
            )? != 1
        {
            return Err(Error::Precondition(
                "no verified address of this account",
            ));
        }
        let details = alt_json::json!({"email":digest,"previous":previous});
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
