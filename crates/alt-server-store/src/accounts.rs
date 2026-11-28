//! Session ownership and explicit local account recovery.
use crate::Jsonb;
use crate::account::{
    Actor, Authority, OPERATOR, actor_of, doer, record, resolve, revoke_credentials,
};
use crate::browser::{audit_details, binding};
use crate::database::Transaction;
use crate::store::{credential_row, instance, integer, now, unsigned};
use crate::{Credential, Error, Result, Store};
use alt_browser_auth::{PublicOrigin, password_hash};
use alt_remote_protocol::DeploymentMode;

#[derive(alt_json::ToJson)]
pub struct ActiveBrowserSession {
    /// A database identifier, never an authentication secret.
    pub id: String,
    pub created_at_unix_ms: String,
    pub expires_at_unix_ms: String,
    pub current: bool,
}
/// the account the browser session of `credential` is of
fn session_account(tx: &mut Transaction<'_>, credential: &Credential) -> Result<String> {
    let session = tx.query_opt(
        "SELECT account FROM alt_web_sessions WHERE token_digest=$1",
        &[&credential.digest],
    )?;
    Ok(session.ok_or(Error::Unauthorized)?.get(0))
}

/// `hash` is the password of `account` from now on: every session and every
/// credential it had ends.
fn new_password(tx: &mut Transaction<'_>, account: &str, hash: &str) -> Result<()> {
    let agent = "SELECT kind='agent' FROM alt_accounts WHERE id=$1";
    if tx.query_one(agent, &[&account])?.get(0) {
        return Err(Error::Precondition("an agent account has no password"));
    }
    let time = integer(now(tx)?)?;
    tx.execute(
        "INSERT INTO alt_account_passwords(account,hash,set_at) VALUES($1,$2,$3) ON CONFLICT(account) DO UPDATE SET hash=excluded.hash,set_at=excluded.set_at",
        &[&account, &hash, &time],
    )?;
    tx.execute(
        "UPDATE alt_accounts SET generation=generation+1 WHERE id=$1",
        &[&account],
    )?;
    revoke_credentials(tx, account)
}

impl Store {
    /// Physical recovery also supports pre-browser backups. The actor, an account
    /// by its id or login name or else the text itself, must already have local
    /// human administrator authority in the restored data; this never creates a
    /// new identity or enables local access in Cloud.
    pub fn recover_local_token(
        &mut self,
        actor: &str,
        token: &str,
        expires: u64,
        reason: &str,
    ) -> Result<()> {
        if self.spec.deployment_mode != DeploymentMode::SelfHosted {
            return Err(Error::Unauthorized);
        }
        if reason.trim().is_empty() || reason.len() > 1024 || reason.chars().any(char::is_control) {
            return Err(Error::Precondition("recovery reason"));
        }
        let mut tx = self.client.transaction()?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        if expires > now(&mut tx)?.saturating_add(3_600_000) {
            return Err(Error::Precondition(
                "recovery credential maximum lifetime is one hour",
            ));
        }
        let actor = &actor_of(&mut tx, actor)?;
        // An account that cannot act is given no token it could not use: its
        // state is restored first, and until then nothing of it is revoked.
        let standing = concat!(
            "SELECT ",
            crate::account::standing!(),
            " FROM alt_accounts a WHERE a.actor_id=$1"
        );
        let standing: Option<String> = tx.query_opt(standing, &[&actor])?.map(|row| row.get(0));
        if standing
            .as_deref()
            .is_some_and(|standing| standing != "active")
        {
            return Err(Error::Precondition(
                "this account is read-only or disabled, and a token of it would do nothing: make it active first, with recover-local-administrator; nothing was revoked",
            ));
        }
        let existing: bool = tx.query_one("SELECT EXISTS(SELECT 1 FROM alt_credentials WHERE actor_id=$1 AND administrator AND identity_source='self_hosted' AND attribution->>'kind'='human') OR COALESCE((SELECT a.administrator AND a.kind='human' FROM alt_accounts a WHERE a.actor_id=$1),false)", &[&actor])?.get(0);
        if !existing {
            return Err(Error::Precondition(
                "existing local human administrator required",
            ));
        }
        let digest = crate::store::token_digest(token);
        let repeated: bool = tx.query_one("SELECT EXISTS(SELECT 1 FROM alt_instance_audit WHERE action='credential.operator_recovery' AND subject_id=$1 AND details->>'credential_id'=$2)", &[&actor, &digest])?.get(0);
        crate::store::insert_known_token(
            &mut tx,
            token,
            actor,
            &alt_remote_protocol::Attribution {
                kind: alt_remote_protocol::ActorKind::Human,
                on_behalf_of: None,
                delegation_id: None,
                agent_session: None,
            },
            DeploymentMode::SelfHosted,
            expires,
            true,
        )?;
        if !repeated {
            tx.execute(
                "UPDATE alt_credentials SET revoked=true,revoked_at=COALESCE(revoked_at,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) WHERE actor_id=$1 AND token_digest<>$2",
                &[&actor, &digest],
            )?;
            audit_details(
                &mut tx,
                OPERATOR,
                "credential.operator_recovery",
                actor,
                &Jsonb(
                    alt_json::json!({"reason":reason,"credential_id":digest,"old_credentials_revoked":true}),
                ),
            )?;
        }
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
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
        let account = session_account(&mut tx, credential)?;
        let time = integer(now(&mut tx)?)?;
        let rows = tx.query("SELECT s.token_digest,s.created_at,s.expires_at FROM alt_web_sessions s JOIN alt_credentials c ON c.token_digest=s.token_digest JOIN alt_accounts a ON a.id=s.account WHERE s.account=$1 AND NOT c.revoked AND s.expires_at>$2 AND s.account_generation=a.generation ORDER BY s.created_at,s.token_digest LIMIT 16", &[&account,&time])?;
        let mut sessions = Vec::new();
        for row in rows {
            let id: String = row.get(0);
            sessions.push(ActiveBrowserSession {
                current: id == credential.digest,
                id,
                created_at_unix_ms: unsigned(row.get(1))?.to_string(),
                expires_at_unix_ms: unsigned(row.get(2))?.to_string(),
            });
        }
        tx.commit()?;
        Ok(sessions)
    }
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
        let account = session_account(&mut tx, credential)?;
        if tx
            .query_opt(
                "SELECT 1 FROM alt_web_sessions WHERE token_digest=$1 AND account=$2",
                &[&id, &account],
            )?
            .is_none()
        {
            return Err(Error::Unauthorized);
        }
        tx.execute(
            "UPDATE alt_credentials SET revoked=true,revoked_at=COALESCE(revoked_at,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) WHERE token_digest=$1",
            &[&id],
        )?;
        audit_details(
            &mut tx,
            &actor,
            "session.revoke",
            id,
            &Jsonb(alt_json::json!({})),
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
    /// Explicit administrative reset revokes every existing credential of the
    /// account, named by its id or login name. An identity with the same email
    /// is never inferred.
    pub fn reset_local_password(
        &mut self,
        admin: &Credential,
        account: &str,
        password: &str,
    ) -> Result<()> {
        let by = Authority::Administrator(admin);
        {
            let mut tx = self.client.transaction()?;
            instance(&mut tx, &self.spec, &self.signing_key)?;
            doer(&mut tx, &self.spec, by)?;
            tx.commit()?;
        }
        let hash = password_hash(password).map_err(|_| Error::Precondition("password policy"))?;
        let mut tx = self.client.transaction()?;
        crate::account::committed(&mut tx)?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let doer = doer(&mut tx, &self.spec, by)?;
        let id =
            resolve(&mut tx, account).map_err(|_| Error::Precondition("unknown local account"))?;
        new_password(&mut tx, &id, &hash)?;
        let details = alt_json::json!({"by":"administrator","credentials_revoked":true});
        record(&mut tx, &id, "password.set", &doer.fact, details)?;
        audit_details(
            &mut tx,
            &doer.audit,
            "account.password_reset",
            &id,
            &Jsonb(alt_json::json!({"credentials_revoked":true})),
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
    /// Physical operator recovery: requires the configured receipt key and DB
    /// access, works only for an existing self-hosted local administrator, and
    /// never becomes an HTTP/bootstrap fallback.
    pub fn recover_local_administrator(
        &mut self,
        account: &str,
        password: &str,
        reason: &str,
    ) -> Result<()> {
        if self.spec.deployment_mode != DeploymentMode::SelfHosted {
            return Err(Error::Unauthorized);
        }
        if reason.trim().is_empty() || reason.len() > 1024 || reason.chars().any(char::is_control) {
            return Err(Error::Precondition("recovery reason"));
        }
        let hash = password_hash(password).map_err(|_| Error::Precondition("password policy"))?;
        let mut tx = self.client.transaction()?;
        crate::account::committed(&mut tx)?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let required = Error::Precondition("existing local administrator required");
        let Ok(id) = resolve(&mut tx, account) else {
            return Err(required);
        };
        let before = "SELECT state FROM alt_accounts WHERE id=$1 AND administrator";
        let Some(before) = tx.query_opt(before, &[&id])? else {
            return Err(required);
        };
        let before: String = before.get(0);
        // an account it finds unable to act can act again, and a fact says so
        if before != "active" {
            tx.execute("UPDATE alt_accounts SET state='active' WHERE id=$1", &[&id])?;
            let details = alt_json::json!({"from":before,"to":"active"});
            record(
                &mut tx,
                &id,
                "account.state_changed",
                &Actor::Operator,
                details,
            )?;
        }
        new_password(&mut tx, &id, &hash)?;
        let details = alt_json::json!({"by":"operator","credentials_revoked":true});
        record(&mut tx, &id, "password.set", &Actor::Operator, details)?;
        audit_details(
            &mut tx,
            OPERATOR,
            "account.administrator_recovery",
            &id,
            &Jsonb(alt_json::json!({"reason":reason,"credentials_revoked":true})),
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
}
