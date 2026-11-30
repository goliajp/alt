//! What the account of a browser session does to itself: it reads what it is,
//! changes what it is called, its password and its addresses, and ends its
//! sessions. Whoever asks is the account of the session and no other; what
//! could not be undone by whoever took over an open session is done only a
//! while after the session proved to be the account.
use crate::account::{Account, Actor, Doer, account_of, committed, locked, record};
use crate::browser::{audit_details, binding};
use crate::database::Transaction;
use crate::store::{credential_row, instance, integer, unsigned};
use crate::{Credential, Error, InstanceSpec, Jsonb, Result, Store};
use alt_browser_auth::PublicOrigin;
use alt_remote_protocol::DeploymentMode;

mod confirm;
mod emails;
mod name;
mod password;
mod sessions;
pub use emails::{SWITCHED_WITHIN_MS, SWITCHES};
pub use sessions::ActiveBrowserSession;

/// how long after a session proved to be its account it is not asked again
pub const CONFIRMED_MS: u64 = 15 * 60 * 1000;

/// what an account is told of itself
#[derive(Clone, Debug, alt_json::ToJson)]
pub struct OwnAccount {
    pub account: Account,
    /// until when the session is taken to be the account without asking again
    pub confirmed_until_unix_ms: String,
    /// The ways the session can prove to be the account, the one to offer
    /// first at the front.
    pub confirmation: Vec<&'static str>,
}

/// what an account asks to do to itself, for what is asked of it first
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asking {
    /// to read, or to end what it is signed in with: an account that only reads may
    Reading,
    /// to change what it is: an account that only reads may not
    Changing,
    /// the same, and only a while after the session proved to be the account
    ChangingConfirmed,
    /// what an account that only reads may do as well, a while after such a proof
    Confirmed,
}

/// the account the browser session of `credential` is of, without a lock on it
pub(crate) fn session_account(tx: &mut Transaction<'_>, credential: &Credential) -> Result<String> {
    let session = tx.query_opt(
        "SELECT account FROM alt_web_sessions WHERE token_digest=$1",
        &[&credential.digest],
    )?;
    Ok(session.ok_or(Error::Unauthorized)?.get(0))
}

/// Whether the session of `credential` proved to be its account a while ago
/// at most. Where it did not, whoever asks is told to prove it first.
pub(crate) fn confirmed(tx: &mut Transaction<'_>, credential: &Credential) -> Result<()> {
    let recent = "SELECT confirmed_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint-$2 FROM alt_web_sessions WHERE token_digest=$1";
    let within = integer(CONFIRMED_MS)?;
    let recent = tx.query_opt(recent, &[&credential.digest, &within])?;
    match recent.map(|row| row.get::<_, bool>(0)) {
        Some(true) => Ok(()),
        Some(false) => Err(Error::Unconfirmed),
        None => Err(Error::Unauthorized),
    }
}

/// Holds the session of `credential` to `account`, which the caller found for
/// it and locked, inside the transaction of what the account does to itself.
pub(crate) fn doer(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    credential: &Credential,
    account: &str,
    asking: Asking,
) -> Result<Doer> {
    if spec.deployment_mode != DeploymentMode::SelfHosted {
        return Err(Error::Unauthorized);
    }
    let audit: String = credential_row(tx, spec, credential)?.get("actor_id");
    if session_account(tx, credential)? != account {
        return Err(Error::Unauthorized);
    }
    crate::account::open(tx, account)?;
    let changes = matches!(asking, Asking::Changing | Asking::ChangingConfirmed);
    if changes && crate::account::reads_only(tx, &audit)? {
        return Err(Error::Precondition(
            "this account only reads: it changes nothing of itself",
        ));
    }
    if matches!(asking, Asking::ChangingConfirmed | Asking::Confirmed) {
        confirmed(tx, credential)?;
    }
    Ok(Doer {
        fact: Actor::Account(account.to_owned()),
        audit,
        operator: false,
    })
}

impl Store {
    /// The transaction of what the account of a session does to itself, with
    /// the account locked before the credential is checked: checked first, the
    /// credential would hold the account shared, and two requests of one
    /// account would each wait for the other to let go.
    pub(crate) fn own(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        asking: Asking,
    ) -> Result<(Transaction<'_>, Doer, String)> {
        let mut tx = self.client.transaction()?;
        committed(&mut tx)?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        let account = session_account(&mut tx, credential)?;
        locked(&mut tx, &[&account])?;
        let doer = doer(&mut tx, &self.spec, credential, &account, asking)?;
        Ok((tx, doer, account))
    }
    /// what the account of the session is, and until when it is not asked to prove so again
    pub fn own_account(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
    ) -> Result<OwnAccount> {
        let (mut tx, _, id) = self.own(credential, origin, Asking::Reading)?;
        let found = format!(
            "SELECT q.*,s.confirmed_at FROM alt_web_sessions s JOIN ({}) q ON q.id=s.account WHERE s.token_digest=$1 AND q.id=$2",
            crate::account::SELECT_ACCOUNT
        );
        let row = tx.query_one(&found, &[&credential.digest, &id])?;
        let until = unsigned(row.get("confirmed_at"))?.saturating_add(CONFIRMED_MS);
        let told = OwnAccount {
            account: account_of(&row)?,
            confirmed_until_unix_ms: until.to_string(),
            confirmation: vec!["password"],
        };
        tx.commit()?;
        Ok(told)
    }
    /// The account is shown by another name from now on. The fact says that it
    /// changed and not what to: no fact holds a name.
    pub fn set_own_display_name(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        name: &str,
    ) -> Result<Account> {
        crate::account::display_name(name)?;
        let (mut tx, doer, id) = self.own(credential, origin, Asking::Changing)?;
        let changed = tx.execute(
            "UPDATE alt_account_profiles SET display_name=$2 WHERE account=$1 AND display_name<>$2",
            &[&id, &name],
        )?;
        if changed == 1 {
            let details = alt_json::json!({});
            record(
                &mut tx,
                &id,
                "profile.display_name_changed",
                &doer.fact,
                details.clone(),
            )?;
            audit_details(
                &mut tx,
                &doer.audit,
                crate::audited::ACCOUNT_DISPLAY_NAME,
                &id,
                &Jsonb(details),
            )?;
        }
        let account = crate::account::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
}
