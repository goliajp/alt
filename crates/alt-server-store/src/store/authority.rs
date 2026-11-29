//! Whether a credential may do what a request asks of a repository, and the repository as a transaction that has locked it sees it.

use super::*;

pub(crate) fn credential_row(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    credential: &Credential,
) -> Result<alt_pg::Row> {
    let row=tx.query_opt("SELECT actor_id,attribution,identity_source,expires_at,revoked,administrator FROM alt_credentials WHERE token_digest=$1 FOR SHARE",&[&credential.digest])?.ok_or(Error::Unauthorized)?;
    if row.get::<_, String>(2) != spec.mode()
        || row.get::<_, bool>(4)
        || unsigned(row.get(3))? <= now(tx)?
    {
        return Err(Error::Unauthorized);
    }
    let delegated = crate::delegation::check(tx, spec, credential, &row)?;
    if delegated {
        crate::telemetry::authenticated(&row);
        return Ok(row);
    }
    if spec.deployment_mode == DeploymentMode::Cloud {
        crate::cloud::check_credential(tx, spec, credential, &row)?;
    } else {
        crate::browser::check_credential(tx, credential, &row.get::<_, String>("actor_id"))?;
    }
    crate::telemetry::authenticated(&row);
    Ok(row)
}
pub(crate) fn require_admin(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    credential: &Credential,
) -> Result<()> {
    let row = credential_row(tx, spec, credential)?;
    // an account that only reads administers nothing
    if !row.get::<_, bool>(5) || crate::account::reads_only(tx, row.get(0))? {
        return Err(Error::Unauthorized);
    }
    Ok(())
}
pub(crate) fn authorize(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    credential: &Credential,
    snapshot: &RepositorySnapshot,
) -> Result<Authorization> {
    authorize_scope(
        tx,
        spec,
        credential,
        &snapshot.scope,
        snapshot.revocation_generation,
    )
}

/// [`authorize`] for what changes something. An account that only reads is
/// refused here, before anything of the change is looked at or taken in.
pub(crate) fn authorize_change(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    credential: &Credential,
    snapshot: &RepositorySnapshot,
) -> Result<Authorization> {
    let generation = snapshot.revocation_generation;
    match authorized(tx, spec, credential, &snapshot.scope, generation)? {
        (_, true) => Err(Error::Unauthorized),
        (auth, false) => Ok(auth),
    }
}

pub(crate) fn authorize_scope(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    credential: &Credential,
    scope: &Scope,
    revocation_generation: u64,
) -> Result<Authorization> {
    Ok(authorized(tx, spec, credential, scope, revocation_generation)?.0)
}

/// what the credential may do in the repository, and whether its account only reads
fn authorized(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    credential: &Credential,
    scope: &Scope,
    revocation_generation: u64,
) -> Result<(Authorization, bool)> {
    let row = credential_row(tx, spec, credential)?;
    let actor: String = row.get(0);
    let granted = concat!(
        "SELECT can_read,publish_records,grants,COALESCE(",
        crate::account::standing_of!("$1"),
        "='read_only',false) FROM alt_grants WHERE actor_id=$1 AND repository=$2"
    );
    let grant = (tx.query_opt(granted, &[&actor, &scope.repository_instance_id])?)
        .ok_or(Error::Unauthorized)?;
    // Administrators do not get implicit access to repository contents.
    if !grant.get::<_, bool>(0) {
        return Err(Error::Unauthorized);
    }
    let mut auth = Authorization {
        scope: scope.clone(),
        runtime_generation: spec.runtime_generation,
        actor_id: actor,
        attribution: row.get::<_, Jsonb>(1).read()?,
        expires_at: unsigned(row.get(3))?,
        revocation_generation,
        grants: grant.get::<_, Jsonb>(2).read()?,
        publish_records: grant.get(1),
    };
    // an account that only reads keeps what it may read and changes no ref and no record
    let reads_only: bool = grant.get(3);
    if reads_only {
        auth.grants.clear();
        auth.publish_records = false;
    }
    crate::delegation::restrict(tx, credential, &mut auth)?;
    Ok((auth, reads_only))
}
pub(crate) fn snapshot(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    repository: &str,
) -> Result<RepositorySnapshot> {
    let row=tx.query_opt("SELECT recovery_epoch,object_format,policy_version,revocation_generation,policies,writes_enabled AND portable_freeze IS NULL AND portable_import IS NULL FROM alt_repositories WHERE id=$1 FOR UPDATE",&[&repository])?.ok_or(Error::Unauthorized)?;
    if row.get::<_, String>(1) != "sha1" {
        return Err(Error::Precondition("unsupported repository object format"));
    }
    let refs = crate::refs::map(
        tx.query_one(crate::refs::REFS_TEXT, &[&repository])?
            .get::<_, Option<&str>>(0),
    )?;
    Ok(RepositorySnapshot {
        scope: Scope {
            installation_id: spec.installation_id.clone(),
            repository_instance_id: repository.into(),
            recovery_epoch: unsigned(row.get(0))?,
        },
        runtime_generation: spec.runtime_generation,
        revocation_generation: unsigned(row.get(3))?,
        policy_version: unsigned(row.get(2))?,
        object_format: ObjectFormat::Sha1,
        refs,
        policies: row.get::<_, Jsonb>(4).read()?,
        approved_publications: BTreeSet::new(),
        writes_enabled: row.get::<_, bool>(5) && crate::cloud::writes_enabled(tx, spec)?,
    })
}
