//! Password sign-in in two steps, so a caller can decide between the password
//! check, which costs one Argon2 computation, and the session write.
use super::{BrowserLogin, audit, binding, sign_in_budget, user};
use crate::store::{instance, integer, now, token_digest};
use crate::{Error, Result, Store};
use alt_browser_auth::{PublicOrigin, password_hash, password_verify};
use alt_remote_protocol::{ActorKind, Attribution, DeploymentMode};

/// a password that matched; opening the session rechecks the account it matched
pub struct PasswordProof {
    account: String,
    generation: i64,
    hash: String,
}

/// What someone signs in as: a login name, or an address in whatever case it is
/// typed. Whether there is such an account is not looked at here.
fn identifier(value: &str) -> Result<String> {
    if value.is_empty()
        || value.len() > 254
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(Error::Unauthorized);
    }
    Ok(value.to_ascii_lowercase())
}

/// The account a sign-in names, where it may sign in with a password: by the
/// login name it has now, or by any verified address of its own. One statement
/// either way, so that neither takes longer to answer than the other; an account
/// that is disabled, merged or closed is not found, like one that is not there.
const NAMED: &str = concat!(
    "SELECT a.id,a.generation,w.hash FROM alt_accounts a JOIN alt_account_passwords w ON w.account=a.id WHERE ",
    crate::account::standing!(),
    "<>'disabled' AND a.id IN (SELECT n.account FROM alt_names n WHERE n.name=$1 AND n.retired_at IS NULL UNION ALL SELECT e.account FROM alt_account_emails e WHERE e.email=$1 AND e.verified_at IS NOT NULL)"
);

/// What a browser said it is when it signed in, as a session keeps it: what
/// of it can be shown, and no more of it than a line.
fn device(agent: Option<&str>) -> Option<String> {
    let shown = |c: &char| c.is_ascii_graphic() || *c == ' ';
    let kept: String = (agent?.chars().filter(shown).take(256)).collect();
    Some(kept.trim().to_owned()).filter(|kept| !kept.is_empty())
}

fn session_ttl(ttl_ms: u64) -> Result<()> {
    if !(60_000..=43_200_000).contains(&ttl_ms) {
        return Err(Error::Limit("session duration"));
    }
    Ok(())
}

/// A sign-in attempt that was let in: counted, and with the account it names
/// where there is one. Checking its password is the part that costs.
pub struct PasswordAttempt {
    saved: Option<PasswordProof>,
    /// As many attempts were made on the account as may be. This one has its
    /// password checked like any other and fails whatever the password is: it
    /// is answered like a wrong one, so that nothing tells an attempt by an
    /// address of the account from one by an address of nobody.
    held: bool,
}

impl PasswordProof {
    pub(crate) fn of(account: String, generation: i64, hash: String) -> Self {
        Self {
            account,
            generation,
            hash,
        }
    }
    /// whether the password that matched is still the one of `account`, unchanged since
    pub(crate) fn holds(&self, account: &str, generation: i64, hash: &str) -> bool {
        self.account == account && self.generation == generation && self.hash == hash
    }
}

impl PasswordAttempt {
    pub(crate) fn of(saved: Option<PasswordProof>, held: bool) -> Self {
        Self { saved, held }
    }
    /// One Argon2 computation, whether or not the attempt names an account, and
    /// the same answer for an unknown account as for a wrong password.
    pub fn check(self, password: &str) -> Result<Option<PasswordProof>> {
        let Some(saved) = self.saved else {
            // A fresh, valid input incurs one Argon2 computation without creating a user.
            let padding = format!("unknown-login:{password}");
            let _ = password_hash(&padding.chars().take(256).collect::<String>())
                .map_err(|_| Error::Integrity("password operation"))?;
            return Ok(None);
        };
        let matched = password_verify(password, &saved.hash);
        if !matched.map_err(|_| Error::Integrity("password encoding"))? || self.held {
            return Ok(None);
        }
        Ok(Some(saved))
    }
}

impl Store {
    /// Lets a sign-in attempt in or refuses it for the number there have been,
    /// before anything of it costs: the attempt is counted and committed here,
    /// and the password is checked afterwards, by whoever has a place to do so.
    pub fn admit_browser_password(
        &mut self,
        origin: &PublicOrigin,
        login: &str,
        password: &str,
        network: std::net::IpAddr,
    ) -> Result<PasswordAttempt> {
        if password.len() > 1024 {
            return Err(Error::Unauthorized);
        }
        let login = identifier(login)?;
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        if self.spec.deployment_mode != DeploymentMode::SelfHosted {
            return Err(Error::Unauthorized);
        }
        binding(&mut tx, origin)?;
        let saved = tx.query_opt(NAMED, &[&login])?;
        // found or not, the attempt is counted by as many statements
        let account: Option<String> = saved.as_ref().map(|saved| saved.get("id"));
        let held = sign_in_budget(&mut tx, &login, account.as_deref(), network)?;
        tx.commit()?;
        if held && saved.is_some() {
            crate::telemetry::sign_in_held();
        }
        Ok(PasswordAttempt {
            held,
            saved: saved.map(|saved| PasswordProof {
                account: saved.get("id"),
                generation: saved.get("generation"),
                hash: saved.get("hash"),
            }),
        })
    }
    /// Login rate admission is committed before the expensive password check.
    /// Unknown accounts receive the same bounded work and generic result.
    pub fn verify_browser_password(
        &mut self,
        origin: &PublicOrigin,
        login: &str,
        password: &str,
        network: std::net::IpAddr,
    ) -> Result<Option<PasswordProof>> {
        if password.len() > 1024 {
            return Ok(None);
        }
        self.admit_browser_password(origin, login, password, network)?
            .check(password)
    }
    /// No session is opened for an account that changed after its password
    /// matched. `agent` is what the browser said it is, where it said so.
    pub fn open_browser_session(
        &mut self,
        origin: &PublicOrigin,
        proof: PasswordProof,
        ttl_ms: u64,
        agent: Option<&str>,
    ) -> Result<Option<BrowserLogin>> {
        session_ttl(ttl_ms)?;
        let PasswordProof {
            account,
            generation,
            hash,
        } = proof;
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        let locked = concat!(
            "SELECT ",
            crate::account::standing!(),
            "<>'disabled' AND a.generation=$2 FROM alt_accounts a WHERE a.id=$1 FOR NO KEY UPDATE OF a"
        );
        let unchanged: bool = (tx.query_one(locked, &[&account, &generation])?).get(0);
        let saved = "SELECT hash FROM alt_account_passwords WHERE account=$1";
        let saved = tx.query_opt(saved, &[&account])?;
        if !unchanged || saved.is_none_or(|row| row.get::<_, String>(0) != hash) {
            return Ok(None);
        }
        let row = tx.query_one(
            &format!("{} WHERE a.id=$1", crate::account::SELECT_ACCOUNT),
            &[&account],
        )?;
        let actor: String = row.get("actor_id");
        let time = now(&mut tx)?;
        let count:i64=tx.query_one("SELECT count(*) FROM alt_web_sessions s JOIN alt_credentials c ON c.token_digest=s.token_digest WHERE s.account=$1 AND s.expires_at>$2 AND s.account_generation=$3 AND NOT c.revoked", &[&account,&integer(time)?,&generation])?.get(0);
        if count >= 16 {
            return Err(Error::Precondition(
                "active session limit; revoke an existing session",
            ));
        }
        let expires = time
            .checked_add(ttl_ms)
            .ok_or(Error::Limit("session expiry"))?;
        let token = alt_browser_auth::token();
        // a service that signs in is a service in what it then does
        let kind = match row.get::<_, &str>("kind") {
            "service" => ActorKind::Service,
            _ => ActorKind::Human,
        };
        let attribution = Attribution {
            kind,
            on_behalf_of: None,
            delegation_id: None,
            agent_session: None,
        };
        crate::store::insert_known_token(
            &mut tx,
            &token,
            &actor,
            &attribution,
            DeploymentMode::SelfHosted,
            expires,
            row.get("administrator"),
        )?;
        tx.execute("INSERT INTO alt_web_sessions(token_digest,account,account_generation,expires_at,created_at,device,last_used_at,confirmed_at) VALUES($1,$2,$3,$4,$5,$6,$5,$5)", &[&token_digest(&token),&account,&generation,&integer(expires)?,&integer(time)?,&device(agent)])?;
        audit(&mut tx, &actor, crate::audited::SESSION_LOGIN, &actor)?;
        let account = user(&row)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(Some(BrowserLogin {
            token,
            expires_at_unix_ms: expires,
            user: account,
        }))
    }
    /// both steps, for a caller that waits for the result however long it takes
    pub fn browser_login(
        &mut self,
        origin: &PublicOrigin,
        login: &str,
        password: &str,
        network: std::net::IpAddr,
        ttl_ms: u64,
    ) -> Result<Option<BrowserLogin>> {
        session_ttl(ttl_ms)?;
        match self.verify_browser_password(origin, login, password, network)? {
            Some(proof) => self.open_browser_session(origin, proof, ttl_ms, None),
            None => Ok(None),
        }
    }
}
