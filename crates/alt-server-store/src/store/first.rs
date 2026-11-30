//! The first token of an instance, which the operator issues with no token to ask by.

use super::*;

impl Store {
    /// Local operator bootstrap. It works only for a self-hosted installation
    /// with no credential rows, and closes permanently after the first token.
    pub fn bootstrap_admin(&mut self, actor: &str, expires_at_unix_ms: u64) -> Result<String> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        tx.batch_execute("LOCK TABLE alt_credentials IN EXCLUSIVE MODE")?;
        if self.spec.deployment_mode != DeploymentMode::SelfHosted
            || !tx
                .query("SELECT 1 FROM alt_credentials LIMIT 1", &[])?
                .is_empty()
        {
            return Err(Error::Unauthorized);
        }
        crate::account::first_actor(&mut tx, actor)?;
        super::tokens::not_of_an_agent(&mut tx, actor)?;
        let attribution = Attribution {
            kind: alt_remote_protocol::ActorKind::Human,
            on_behalf_of: None,
            delegation_id: None,
            agent_session: None,
        };
        let token = insert_token(
            &mut tx,
            actor,
            &attribution,
            self.spec.deployment_mode,
            expires_at_unix_ms,
            true,
        )?;
        tx.commit()?;
        Ok(token)
    }
    /// Explicit operator initialization with a secret already fsynced by the
    /// caller. Exact replay is allowed; a failed response cannot strand an
    /// installation with an unknowable randomly generated first credential.
    pub fn bootstrap_admin_with_token(
        &mut self,
        actor: &str,
        expires_at_unix_ms: u64,
        token: &str,
    ) -> Result<()> {
        validate_token(token)?;
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        tx.batch_execute("LOCK TABLE alt_credentials IN EXCLUSIVE MODE")?;
        if self.spec.deployment_mode != DeploymentMode::SelfHosted {
            return Err(Error::Unauthorized);
        }
        let attribution = Attribution {
            kind: alt_remote_protocol::ActorKind::Human,
            on_behalf_of: None,
            delegation_id: None,
            agent_session: None,
        };
        let rows = tx.query("SELECT token_digest FROM alt_credentials LIMIT 2", &[])?;
        if !rows.is_empty()
            && (rows.len() != 1 || rows[0].get::<_, String>(0) != token_digest(token))
        {
            return Err(Error::Unauthorized);
        }
        crate::account::first_actor(&mut tx, actor)?;
        super::tokens::not_of_an_agent(&mut tx, actor)?;
        insert_known_token(
            &mut tx,
            token,
            actor,
            &attribution,
            self.spec.deployment_mode,
            expires_at_unix_ms,
            true,
        )?;
        crate::browser::audit_details(
            &mut tx,
            actor,
            crate::audited::INSTANCE_BOOTSTRAP,
            actor,
            &Jsonb(
                alt_json::json!({"credential_id":token_digest(token),"expires_at_unix_ms":expires_at_unix_ms.to_string()}),
            ),
        )?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)
    }
}
