//! The tokens of credentials: what they look like, and how one is written down.

use super::*;

pub(crate) fn token_digest(token: &str) -> String {
    alt_hash::blake3::derive_key("jp.golia.alt.server-token.v1", token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(super) fn insert_token(
    tx: &mut Transaction<'_>,
    actor: &str,
    attribution: &Attribution,
    source: DeploymentMode,
    expires: u64,
    administrator: bool,
) -> Result<String> {
    let mut secret = [0u8; 32];
    alt_os::random::fill(&mut secret)?;
    let token = format!(
        "alt1_{}",
        secret
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    insert_known_token(
        tx,
        &token,
        actor,
        attribution,
        source,
        expires,
        administrator,
    )?;
    Ok(token)
}
pub(crate) fn validate_token(token: &str) -> Result<()> {
    if token.len() != 69
        || !token.starts_with("alt1_")
        || !token.as_bytes()[5..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return Err(Error::Unauthorized);
    }
    Ok(())
}
/// refuses the name the audit keeps for the operator
pub(crate) fn not_the_operator(actor: &str) -> Result<()> {
    if actor == crate::account::OPERATOR {
        return Err(Error::Precondition(
            "this actor name is the operator's: no token and no account goes by it",
        ));
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert_known_token(
    tx: &mut Transaction<'_>,
    token: &str,
    actor: &str,
    attribution: &Attribution,
    source: DeploymentMode,
    expires: u64,
    administrator: bool,
) -> Result<()> {
    validate_token(token)?;
    Scope {
        installation_id: actor.into(),
        repository_instance_id: "actor".into(),
        recovery_epoch: 1,
    }
    .validate()?;
    not_the_operator(actor)?;
    attribution.validate()?;
    if expires <= now(tx)? {
        return Err(Error::Precondition("credential expiry"));
    }
    let digest = token_digest(token);
    let attribution = Jsonb::from(attribution)?;
    crate::account::issued_to(tx, actor)?;
    tx.execute("INSERT INTO alt_credentials(token_digest,actor_id,attribution,identity_source,expires_at,administrator) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(token_digest) DO NOTHING",&[&digest,&actor,&attribution,&mode(source),&integer(expires)?,&administrator])?;
    let row=tx.query_one("SELECT actor_id,attribution,identity_source,expires_at,administrator,revoked FROM alt_credentials WHERE token_digest=$1 FOR SHARE",&[&digest])?;
    if row.get::<_, String>(0) != actor
        || row.get::<_, Jsonb>(1) != attribution
        || row.get::<_, String>(2) != mode(source)
        || row.get::<_, i64>(3) != integer(expires)?
        || row.get::<_, bool>(4) != administrator
        || row.get::<_, bool>(5)
    {
        return Err(Error::Precondition(
            "credential secret already has different or revoked claims",
        ));
    }
    Ok(())
}

/// An agent account is given what it acts with by the account it stands
/// under, as a delegation that names both. A token issued here would say a
/// person or a service acts, and the agent would act as one.
pub(super) fn not_of_an_agent(tx: &mut Transaction<'_>, actor: &str) -> Result<()> {
    let agent = "SELECT EXISTS(SELECT 1 FROM alt_accounts WHERE actor_id=$1 AND kind='agent')";
    if tx.query_one(agent, &[&actor])?.get(0) {
        return Err(Error::Precondition(
            "an agent account is issued no token: the account it stands under delegates to it",
        ));
    }
    Ok(())
}

impl Store {
    /// A token for `actor`: an account, by its id or login name, or where no
    /// account is called that the text itself.
    pub fn issue_local_token(
        &mut self,
        admin: &Credential,
        actor: &str,
        attribution: &Attribution,
        expires_at_unix_ms: u64,
        administrator: bool,
    ) -> Result<String> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        require_admin(&mut tx, &self.spec, admin)?;
        if self.spec.deployment_mode != DeploymentMode::SelfHosted
            || attribution.kind == alt_remote_protocol::ActorKind::Agent
        {
            return Err(Error::Unauthorized);
        }
        let actor = &crate::account::actor_of(&mut tx, actor)?;
        not_of_an_agent(&mut tx, actor)?;
        let token = insert_token(
            &mut tx,
            actor,
            attribution,
            self.spec.deployment_mode,
            expires_at_unix_ms,
            administrator,
        )?;
        crate::browser::audit_admin(
            &mut tx,
            &self.spec,
            admin,
            crate::audited::CREDENTIAL_ISSUE,
            actor,
            Jsonb(
                alt_json::json!({"credential_id":token_digest(&token),"attribution":attribution,"expires_at_unix_ms":expires_at_unix_ms.to_string(),"administrator":administrator}),
            ),
        )?;
        tx.commit()?;
        Ok(token)
    }
    /// Register a separately generated, privately persisted operator secret.
    /// Reuse with different claims is rejected rather than rotating authority.
    pub fn issue_local_token_with_secret(
        &mut self,
        admin: &Credential,
        token: &str,
        actor: &str,
        attribution: &Attribution,
        expires_at_unix_ms: u64,
        administrator: bool,
    ) -> Result<()> {
        validate_token(token)?;
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        require_admin(&mut tx, &self.spec, admin)?;
        if self.spec.deployment_mode != DeploymentMode::SelfHosted
            || attribution.kind == alt_remote_protocol::ActorKind::Agent
        {
            return Err(Error::Unauthorized);
        }
        let actor = &crate::account::actor_of(&mut tx, actor)?;
        not_of_an_agent(&mut tx, actor)?;
        insert_known_token(
            &mut tx,
            token,
            actor,
            attribution,
            self.spec.deployment_mode,
            expires_at_unix_ms,
            administrator,
        )?;
        crate::browser::audit_admin(
            &mut tx,
            &self.spec,
            admin,
            crate::audited::CREDENTIAL_ISSUE,
            actor,
            Jsonb(
                alt_json::json!({"credential_id":token_digest(token),"attribution":attribution,"expires_at_unix_ms":expires_at_unix_ms.to_string(),"administrator":administrator}),
            ),
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
}
