//! A session proves once more that it is its account, by the password of the
//! account. The attempts are counted with the sign-ins: for the account, and
//! told to whoever makes them, who is signed in to it already.
use super::{Asking, CONFIRMED_MS};
use crate::browser::{PasswordAttempt, PasswordProof, audit, binding, sign_in_budget};
use crate::store::{credential_row, instance, integer, now};
use crate::{Credential, Error, Result, Store};
use alt_browser_auth::PublicOrigin;
use alt_remote_protocol::DeploymentMode;

impl Store {
    /// Lets an attempt to prove the session in, counted and committed before
    /// its password is checked, which is the part that costs.
    pub fn admit_confirmation(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        network: std::net::IpAddr,
    ) -> Result<PasswordAttempt> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        if self.spec.deployment_mode != DeploymentMode::SelfHosted {
            return Err(Error::Unauthorized);
        }
        binding(&mut tx, origin)?;
        credential_row(&mut tx, &self.spec, credential)?;
        let account = super::session_account(&mut tx, credential)?;
        let saved = tx.query_one(
            "SELECT a.generation,n.name,(SELECT w.hash FROM alt_account_passwords w WHERE w.account=a.id) FROM alt_accounts a JOIN alt_names n ON n.account=a.id AND n.retired_at IS NULL WHERE a.id=$1",
            &[&account],
        )?;
        let name: String = saved.get(1);
        let held = sign_in_budget(&mut tx, &name, Some(&account), network)?;
        tx.commit()?;
        let proof = (saved.get::<_, Option<String>>(2))
            .map(|hash| PasswordProof::of(account, saved.get(0), hash));
        Ok(PasswordAttempt::of(proof, held))
    }
    /// The session of `credential` proved to be its account now: until when it
    /// is not asked again. Nothing is written for a proof of an account that
    /// changed since its password matched.
    pub fn confirm_identity(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        proof: &PasswordProof,
    ) -> Result<String> {
        let (mut tx, doer, id) = self.own(credential, origin, Asking::Reading)?;
        self::unchanged(&mut tx, &id, proof)?;
        let time = now(&mut tx)?;
        tx.execute(
            "UPDATE alt_web_sessions SET confirmed_at=$2 WHERE token_digest=$1",
            &[&credential.digest, &integer(time)?],
        )?;
        audit(&mut tx, &doer.audit, "session.confirm", &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(time.saturating_add(CONFIRMED_MS).to_string())
    }
}

/// refuses a proof where the account or its password changed since the password matched
pub(super) fn unchanged(
    tx: &mut crate::database::Transaction<'_>,
    account: &str,
    proof: &PasswordProof,
) -> Result<()> {
    let saved = tx.query_opt(
        "SELECT a.generation,w.hash FROM alt_accounts a JOIN alt_account_passwords w ON w.account=a.id WHERE a.id=$1",
        &[&account],
    )?;
    match saved {
        Some(row) if proof.holds(account, row.get(0), row.get(1)) => Ok(()),
        _ => Err(Error::Unauthorized),
    }
}
