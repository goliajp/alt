//! What an administrator lets an actor do in a repository.

use super::*;

impl Store {
    /// What `actor` may do in a repository: an account, by its id or login name,
    /// or where no account is called that the text itself.
    pub fn set_grants(
        &mut self,
        admin: &Credential,
        repository: &str,
        actor: &str,
        can_read: bool,
        publish_records: bool,
        grants: &[Grant],
    ) -> Result<()> {
        for grant in grants {
            grant.validate()?;
        }
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let _ = snapshot(&mut tx, &self.spec, repository)?;
        require_admin(&mut tx, &self.spec, admin)?;
        let actor = &crate::account::actor_of(&mut tx, actor)?;
        crate::account::issued_to(&mut tx, actor)?;
        tx.execute("INSERT INTO alt_grants(actor_id,repository,can_read,publish_records,grants) VALUES($1,$2,$3,$4,$5) ON CONFLICT(actor_id,repository) DO UPDATE SET can_read=excluded.can_read,publish_records=excluded.publish_records,grants=excluded.grants",&[&actor,&repository,&can_read,&publish_records,&Jsonb::from(&grants)?])?;
        tx.execute(
            "UPDATE alt_repositories SET revocation_generation=revocation_generation+1 WHERE id=$1",
            &[&repository],
        )?;
        crate::browser::audit_admin(
            &mut tx,
            &self.spec,
            admin,
            crate::audited::REPOSITORY_GRANTS,
            repository,
            Jsonb(
                alt_json::json!({"actor_id":actor,"can_read":can_read,"publish_records":publish_records,"grants":grants}),
            ),
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn set_review_grant(
        &mut self,
        admin: &Credential,
        repository: &str,
        actor: &str,
        can_review: bool,
    ) -> Result<()> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        snapshot(&mut tx, &self.spec, repository)?;
        require_admin(&mut tx, &self.spec, admin)?;
        let actor = &crate::account::actor_of(&mut tx, actor)?;
        crate::account::issued_to(&mut tx, actor)?;
        tx.execute("INSERT INTO alt_review_grants VALUES($1,$2,$3) ON CONFLICT(repository,actor_id) DO UPDATE SET can_review=excluded.can_review", &[&repository,&actor,&can_review])?;
        tx.execute(
            "UPDATE alt_repositories SET revocation_generation=revocation_generation+1 WHERE id=$1",
            &[&repository],
        )?;
        crate::browser::audit_admin(
            &mut tx,
            &self.spec,
            admin,
            crate::audited::REPOSITORY_REVIEW_GRANT,
            repository,
            Jsonb(alt_json::json!({"actor_id":actor,"can_review":can_review})),
        )?;
        tx.commit()?;
        Ok(())
    }
}
