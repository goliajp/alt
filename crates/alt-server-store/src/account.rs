//! Accounts: the id a person, an agent or a service has in this instance, the
//! names and addresses it goes by, and the facts of what was done to it. What a
//! credential, a session or a grant belongs to is an account; a name or an
//! address only leads to one.
use crate::database::Transaction;
use crate::store::{credential_row, integer, now, require_admin};
use crate::{Credential, Error, InstanceSpec, Jsonb, Result};
use alt_remote_protocol::DeploymentMode;

mod change;
mod create;
mod emails;
mod ids;
mod read;
pub use create::NewAccount;
pub use ids::{EMAIL_RULE, email_address, login_name};
pub(crate) use ids::{email_digest, migrated_name, new_id, unused};
pub use read::{Account, AccountDetail, AccountEmail};
pub(crate) use read::{SELECT_ACCOUNT, account_of};

/// what the facts and the audit name a physical operator by
pub(crate) const OPERATOR: &str = "local-operator";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    Human,
    Agent,
    Service,
    /// belongs to an organization, which says so when it makes the account
    Managed,
}
impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
            Self::Service => "service",
            Self::Managed => "managed",
        }
    }
    pub fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "human" => Self::Human,
            "agent" => Self::Agent,
            "service" => Self::Service,
            "managed" => Self::Managed,
            _ => return Err(Error::Precondition("account kind")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountState {
    Active,
    /// reads what it may read, and changes nothing
    ReadOnly,
    Disabled,
}
impl AccountState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::ReadOnly => "read_only",
            Self::Disabled => "disabled",
        }
    }
    pub fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "active" => Self::Active,
            "read_only" => Self::ReadOnly,
            "disabled" => Self::Disabled,
            _ => return Err(Error::Precondition("account state")),
        })
    }
}

/// Who changes an account: whoever has the database and the receipt key of a
/// self-hosted instance, or an administrator by a credential.
#[derive(Clone, Copy)]
pub enum Authority<'a> {
    Operator,
    Administrator(&'a Credential),
}

/// whoever a change is done by, as the facts name them and as the audit does
pub(crate) struct Doer {
    /// the id of the account, or [`OPERATOR`]
    pub(crate) fact: String,
    /// the actor id of the credential, or [`OPERATOR`]
    pub(crate) audit: String,
    pub(crate) operator: bool,
}

/// Checks that `by` may change accounts, inside the transaction of the change.
pub(crate) fn doer(
    tx: &mut Transaction<'_>,
    spec: &InstanceSpec,
    by: Authority<'_>,
) -> Result<Doer> {
    if spec.deployment_mode != DeploymentMode::SelfHosted {
        return Err(Error::Unauthorized);
    }
    let Authority::Administrator(admin) = by else {
        return Ok(Doer {
            fact: OPERATOR.into(),
            audit: OPERATOR.into(),
            operator: true,
        });
    };
    require_admin(tx, spec, admin)?;
    let audit: String = credential_row(tx, spec, admin)?.get("actor_id");
    let account = tx.query_opt("SELECT id FROM alt_accounts WHERE actor_id=$1", &[&audit])?;
    Ok(Doer {
        fact: account.map_or_else(|| audit.clone(), |row| row.get(0)),
        audit,
        operator: false,
    })
}

/// one more fact about `account`
pub(crate) fn record(
    tx: &mut Transaction<'_>,
    account: &str,
    event: &str,
    actor: &str,
    details: alt_json::Value,
) -> Result<()> {
    let time = integer(now(tx)?)?;
    tx.execute(
        "INSERT INTO alt_account_events(account,event,actor,details,occurred_at,recorded_at) VALUES($1,$2,$3,$4,$5,$5)",
        &[&account, &event, &actor, &Jsonb(details), &time],
    )?;
    Ok(())
}

/// The account `reference` names, by its id or by the login name it has now,
/// locked for the change that follows.
pub(crate) fn resolve(tx: &mut Transaction<'_>, reference: &str) -> Result<String> {
    let found = if reference.starts_with("acct_") {
        tx.query_opt(
            "SELECT id FROM alt_accounts WHERE id=$1 FOR UPDATE",
            &[&reference],
        )?
    } else {
        tx.query_opt(
            "SELECT a.id FROM alt_accounts a JOIN alt_names n ON n.account=a.id WHERE n.name=$1 AND n.retired_at IS NULL FOR UPDATE OF a",
            &[&reference],
        )?
    };
    Ok(found.ok_or(Error::Precondition("unknown account"))?.get(0))
}

/// revokes every credential issued to the actor id of `account`
pub(crate) fn revoke_credentials(tx: &mut Transaction<'_>, account: &str) -> Result<()> {
    tx.execute(
        "UPDATE alt_credentials SET revoked=true,revoked_at=COALESCE(revoked_at,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) WHERE actor_id=(SELECT actor_id FROM alt_accounts WHERE id=$1)",
        &[&account],
    )?;
    Ok(())
}

/// What a grant or a token is issued to where it is asked for `reference`: the
/// actor id of the account of that id or login name, and where there is none
/// the text itself, which is then what a token without an account goes by.
pub(crate) fn actor_of(tx: &mut Transaction<'_>, reference: &str) -> Result<String> {
    let found = tx.query_opt(
        "SELECT a.actor_id FROM alt_accounts a WHERE a.id=$1 OR a.id=(SELECT n.account FROM alt_names n WHERE n.name=$1 AND n.retired_at IS NULL)",
        &[&reference],
    )?;
    Ok(found.map_or_else(|| reference.to_owned(), |row| row.get(0)))
}
