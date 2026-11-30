//! Browser sessions of local accounts. They share the same credential and
//! repository authorization checks as CLI/Git. Cloud cannot create local users.
use crate::Jsonb;
use crate::account::{Authority, NewAccount, account_of};
use crate::database::Transaction;
use crate::store::{credential_row, instance, integer, now, require_admin, unsigned};
use crate::{Account, AccountKind, AccountState, Credential, Error, Result, Store};
use alt_browser_auth::PublicOrigin;
use alt_remote_protocol::DeploymentMode;
mod budget;
mod login;
pub(crate) use budget::{
    code_budget, confirmation_budget, login_budget, sign_in_budget, start_budget,
};
pub use login::{PasswordAttempt, PasswordProof};

#[derive(Clone, alt_json::ToJson)]
pub struct LocalUser {
    /// the id of the account; of a Cloud identity, what the platform calls it
    pub id: String,
    pub actor_id: String,
    pub login_name: String,
    pub display_name: String,
    pub kind: String,
    pub state: String,
    pub administrator: bool,
    pub generation: u64,
}
impl From<Account> for LocalUser {
    fn from(account: Account) -> Self {
        Self {
            id: account.id,
            actor_id: account.actor_id,
            login_name: account.login_name,
            display_name: account.display_name,
            kind: account.kind,
            state: account.state,
            administrator: account.administrator,
            generation: account.generation,
        }
    }
}
pub struct BrowserLogin {
    pub token: String,
    pub expires_at_unix_ms: u64,
    pub user: LocalUser,
}
#[derive(alt_json::ToJson)]
pub struct BrowserSession {
    pub user: LocalUser,
    pub expires_at_unix_ms: u64,
}

/// A session that is good and was last used a minute ago or longer was used
/// now: a request in sixty writes this, and the others only find it written.
const USED: &str = "UPDATE alt_web_sessions SET last_used_at=floor(extract(epoch FROM clock_timestamp())*1000)::bigint WHERE token_digest=(SELECT s.token_digest FROM alt_web_sessions s JOIN alt_credentials c ON c.token_digest=s.token_digest JOIN alt_accounts a ON a.id=s.account AND a.generation=s.account_generation WHERE s.token_digest=$1 AND NOT c.revoked AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND s.last_used_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint-60000 FOR UPDATE OF s SKIP LOCKED)";

fn user(row: &alt_pg::Row) -> Result<LocalUser> {
    Ok(account_of(row)?.into())
}
pub(crate) fn audit(
    tx: &mut Transaction<'_>,
    actor: &str,
    action: crate::audited::Action,
    subject: &str,
) -> Result<()> {
    audit_details(tx, actor, action, subject, &Jsonb(alt_json::json!({})))
}
pub(crate) fn audit_details(
    tx: &mut Transaction<'_>,
    actor: &str,
    action: crate::audited::Action,
    subject: &str,
    details: &Jsonb,
) -> Result<()> {
    let time = integer(now(tx)?)?;
    tx.execute("INSERT INTO alt_instance_audit(actor_id,action,subject_id,details,occurred_at) VALUES($1,$2,$3,$4,$5)", &[&actor,&action.0,&subject,&details,&time])?;
    Ok(())
}
pub(crate) fn audit_admin(
    tx: &mut Transaction<'_>,
    spec: &crate::InstanceSpec,
    admin: &Credential,
    action: crate::audited::Action,
    subject: &str,
    details: Jsonb,
) -> Result<()> {
    let actor: String = credential_row(tx, spec, admin)?.get("actor_id");
    audit_details(tx, &actor, action, subject, &details)
}

pub(crate) fn binding(tx: &mut Transaction<'_>, origin: &PublicOrigin) -> Result<()> {
    let saved = tx.query_opt(
        "SELECT public_origin FROM alt_browser_binding WHERE singleton FOR SHARE",
        &[],
    )?;
    if saved.is_none_or(|row| row.get::<_, String>(0) != origin.as_str()) {
        return Err(Error::Unauthorized);
    }
    Ok(())
}
impl Store {
    /// Operator action. An existing origin is immutable without an explicit
    /// instance migration; deployment cannot silently retarget browser sessions.
    pub fn enable_browser(&mut self, admin: &Credential, origin: &PublicOrigin) -> Result<()> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        require_admin(&mut tx, &self.spec, admin)?;
        tx.execute("INSERT INTO alt_browser_binding(singleton,public_origin) VALUES(true,$1) ON CONFLICT(singleton) DO NOTHING", &[&origin.as_str()])?;
        binding(&mut tx, origin)?;
        let actor: String = credential_row(&mut tx, &self.spec, admin)?.get("actor_id");
        audit(
            &mut tx,
            &actor,
            crate::audited::BROWSER_ENABLE,
            origin.as_str(),
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
    pub fn check_browser_binding(&mut self, origin: Option<&PublicOrigin>) -> Result<()> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        match origin {
            Some(origin) => binding(&mut tx, origin)?,
            None => {
                if tx
                    .query_opt("SELECT 1 FROM alt_browser_binding WHERE singleton", &[])?
                    .is_some()
                {
                    return Err(Error::Precondition("browser configuration required"));
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn local_users(
        &mut self,
        admin: &Credential,
        after: &str,
        limit: usize,
    ) -> Result<Vec<LocalUser>> {
        let accounts = self.accounts(Authority::Administrator(admin), after, limit)?;
        Ok(accounts.into_iter().map(LocalUser::from).collect())
    }
    /// the account of a person, made by an administrator in the browser
    pub fn create_local_user(
        &mut self,
        admin: &Credential,
        login: &str,
        display_name: &str,
        password: &str,
        administrator: bool,
    ) -> Result<LocalUser> {
        let new = NewAccount {
            kind: AccountKind::Human,
            login_name: login,
            display_name,
            administrator,
            parent: None,
            password: Some(password),
            reserved_name: false,
            principal: None,
        };
        Ok(self
            .create_account(Authority::Administrator(admin), &new)?
            .into())
    }
    pub fn browser_session(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
    ) -> Result<BrowserSession> {
        if self.spec.deployment_mode == DeploymentMode::Cloud {
            return self.cloud_browser_session(credential, origin);
        }
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        // Before the credential is checked, which holds the session shared: two
        // requests of one session would each wait for the other to let go of
        // it. A session another request has is left to that request.
        tx.execute(USED, &[&credential.digest])?;
        credential_row(&mut tx, &self.spec, credential)?;
        let found = format!(
            "SELECT q.*,s.expires_at FROM alt_web_sessions s JOIN ({}) q ON q.id=s.account WHERE s.token_digest=$1",
            crate::account::SELECT_ACCOUNT
        );
        let row = (tx.query_opt(&found, &[&credential.digest])?).ok_or(Error::Unauthorized)?;
        let value = BrowserSession {
            user: user(&row)?,
            expires_at_unix_ms: unsigned(row.get("expires_at"))?,
        };
        tx.commit()?;
        Ok(value)
    }
    pub fn browser_logout(&mut self, credential: &Credential, origin: &PublicOrigin) -> Result<()> {
        if self.spec.deployment_mode == DeploymentMode::Cloud {
            return self.revoke_cloud_browser_session(
                credential,
                origin,
                &credential.digest.clone(),
            );
        }
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        tx.query_opt(
            "SELECT token_digest FROM alt_credentials WHERE token_digest=$1 FOR UPDATE",
            &[&credential.digest],
        )?
        .ok_or(Error::Unauthorized)?;
        let row = credential_row(&mut tx, &self.spec, credential)?;
        if tx
            .query_opt(
                "SELECT 1 FROM alt_web_sessions WHERE token_digest=$1",
                &[&credential.digest],
            )?
            .is_none()
        {
            return Err(Error::Unauthorized);
        }
        tx.execute(
            "UPDATE alt_credentials SET revoked=true,revoked_at=COALESCE(revoked_at,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) WHERE token_digest=$1",
            &[&credential.digest],
        )?;
        let actor: String = row.get("actor_id");
        audit(&mut tx, &actor, crate::audited::SESSION_LOGOUT, &actor)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
    pub fn disable_local_user(
        &mut self,
        admin: &Credential,
        account: &str,
        disabled: bool,
    ) -> Result<()> {
        let state = if disabled {
            AccountState::Disabled
        } else {
            AccountState::Active
        };
        self.set_account_state(Authority::Administrator(admin), account, state)?;
        Ok(())
    }
}

/// Called by every credential read inside its authorizing transaction. Existing
/// API tokens retain their explicit capabilities, while disabling the account,
/// or the account it stands under, or advancing a browser session's account
/// generation takes effect immediately.
pub(crate) fn check_credential(
    tx: &mut Transaction<'_>,
    credential: &Credential,
    actor: &str,
) -> Result<()> {
    if crate::account::of_actor(tx, actor)?.as_deref() == Some("disabled") {
        return Err(Error::Unauthorized);
    }
    let time = integer(now(tx)?)?;
    if let Some(row)=tx.query_opt("SELECT s.account_generation,a.generation,s.expires_at FROM alt_web_sessions s JOIN alt_accounts a ON a.id=s.account WHERE s.token_digest=$1 FOR SHARE OF s,a", &[&credential.digest])? && (row.get::<_,i64>(0)!=row.get::<_,i64>(1)||row.get::<_,i64>(2)<=time) {return Err(Error::Unauthorized);}
    Ok(())
}
