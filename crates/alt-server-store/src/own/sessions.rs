//! The sessions an account is signed in with, as it ends them itself.
use super::Asking;
use crate::browser::{audit_details, binding};
use crate::store::{credential_row, instance, integer, now, unsigned};
use crate::{Credential, Error, Jsonb, Result, Store};
use alt_browser_auth::PublicOrigin;
use alt_remote_protocol::DeploymentMode;

/// a session an account is signed in with, as the account is shown it
#[derive(alt_json::ToJson)]
pub struct ActiveBrowserSession {
    /// A database identifier, never an authentication secret.
    pub id: String,
    /// what signed in, as it named itself, where it did
    pub device: Option<String>,
    pub created_at_unix_ms: String,
    /// within a minute: a request in sixty writes it; none where it is not kept
    pub last_used_at_unix_ms: Option<String>,
    pub expires_at_unix_ms: String,
    pub current: bool,
}

impl Store {
    pub fn browser_sessions(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
    ) -> Result<Vec<ActiveBrowserSession>> {
        if self.spec.deployment_mode == DeploymentMode::Cloud {
            return self.cloud_browser_sessions(credential, origin);
        }
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        credential_row(&mut tx, &self.spec, credential)?;
        let account = super::session_account(&mut tx, credential)?;
        let time = integer(now(&mut tx)?)?;
        let rows = tx.query("SELECT s.token_digest,s.created_at,s.expires_at,s.device,s.last_used_at FROM alt_web_sessions s JOIN alt_credentials c ON c.token_digest=s.token_digest JOIN alt_accounts a ON a.id=s.account WHERE s.account=$1 AND NOT c.revoked AND s.expires_at>$2 AND s.account_generation=a.generation ORDER BY s.created_at,s.token_digest LIMIT 16", &[&account,&time])?;
        let mut sessions = Vec::new();
        for row in rows {
            let id: String = row.get(0);
            sessions.push(ActiveBrowserSession {
                current: id == credential.digest,
                id,
                device: row.get(3),
                created_at_unix_ms: unsigned(row.get(1))?.to_string(),
                last_used_at_unix_ms: Some(unsigned(row.get(4))?.to_string()),
                expires_at_unix_ms: unsigned(row.get(2))?.to_string(),
            });
        }
        tx.commit()?;
        Ok(sessions)
    }
    /// One session of the account ends. Another than the one that asks ends
    /// only a while after the asking one proved to be the account: whoever
    /// took over an open session does not sign its owner out elsewhere.
    pub fn revoke_browser_session(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        id: &str,
    ) -> Result<()> {
        if self.spec.deployment_mode == DeploymentMode::Cloud {
            return self.revoke_cloud_browser_session(credential, origin, id);
        }
        alt_task::check_id(id).map_err(|_| Error::Unauthorized)?;
        let mut tx = self.client.transaction()?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        let actor: String = credential_row(&mut tx, &self.spec, credential)?.get("actor_id");
        let account = super::session_account(&mut tx, credential)?;
        if tx
            .query_opt(
                "SELECT 1 FROM alt_web_sessions WHERE token_digest=$1 AND account=$2",
                &[&id, &account],
            )?
            .is_none()
        {
            return Err(Error::Unauthorized);
        }
        if id != credential.digest {
            super::confirmed(&mut tx, credential)?;
        }
        tx.execute(
            "UPDATE alt_credentials SET revoked=true,revoked_at=COALESCE(revoked_at,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) WHERE token_digest=$1",
            &[&id],
        )?;
        audit_details(
            &mut tx,
            &actor,
            crate::audited::SESSION_REVOKE,
            id,
            &Jsonb(alt_json::json!({})),
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
    /// Every session of the account but the one that asks ends now: how many
    /// that were. What they were signed in on is refused from its next request.
    pub fn revoke_other_browser_sessions(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
    ) -> Result<u64> {
        if self.spec.deployment_mode != DeploymentMode::SelfHosted {
            return Err(Error::Unauthorized);
        }
        let mut tx = self.client.transaction()?;
        crate::account::committed(&mut tx)?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        let id = super::session_account(&mut tx, credential)?;
        crate::account::locked(&mut tx, &[&id])?;
        let doer = super::doer(&mut tx, &self.spec, credential, &id, Asking::Confirmed)?;
        let time = integer(now(&mut tx)?)?;
        let ended = tx.execute(
            "UPDATE alt_credentials SET revoked=true,revoked_at=COALESCE(revoked_at,$3) WHERE NOT revoked AND token_digest IN (SELECT token_digest FROM alt_web_sessions WHERE account=$1 AND token_digest<>$2)",
            &[&id, &credential.digest, &time],
        )?;
        let details = Jsonb(alt_json::json!({"sessions":ended}));
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::SESSION_REVOKE_OTHERS,
            &id,
            &details,
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(ended)
    }
}
