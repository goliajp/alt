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
mod keys;
mod read;
mod standing;
pub use create::NewAccount;
pub use emails::UNVERIFIED_EMAIL_MS;
pub(crate) use emails::unverified_over as unverified_emails_over;
pub use ids::{EMAIL_RULE, email_address, login_name};
pub(crate) use ids::{migrated_name, new_id, unused};
pub use keys::EmailKeys;
pub use read::{Account, AccountDetail, AccountEmail};
pub(crate) use read::{SELECT_ACCOUNT, account_of};
pub(crate) use standing::{of_actor, open, reads_only, standing, standing_of, takes_agents};

/// What the audit of the instance names a physical operator by. No token is
/// issued to an actor of this name, and no account is made of one: what the
/// audit says the operator did, nobody with a token did.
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

/// Whoever did what a fact tells of. The three are told apart in the row: an
/// actor without an account is no account, and neither is the operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Actor {
    /// by its id
    Account(String),
    /// an actor that tokens were issued to and that has no account
    Principal(String),
    /// whoever has the database and the keys of the instance
    Operator,
    /// the server itself, as it runs
    Server,
}
impl Actor {
    fn kind(&self) -> &'static str {
        match self {
            Self::Account(_) => "account",
            Self::Principal(_) => "principal",
            Self::Operator => "operator",
            Self::Server => "server",
        }
    }
    fn name(&self) -> Option<&str> {
        match self {
            Self::Account(name) | Self::Principal(name) => Some(name),
            Self::Operator | Self::Server => None,
        }
    }
    pub(crate) fn is_account(&self, id: &str) -> bool {
        matches!(self, Self::Account(own) if own == id)
    }
}

/// whoever a change is done by, as the facts name them and as the audit does
pub(crate) struct Doer {
    pub(crate) fact: Actor,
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
            fact: Actor::Operator,
            audit: OPERATOR.into(),
            operator: true,
        });
    };
    require_admin(tx, spec, admin)?;
    let audit: String = credential_row(tx, spec, admin)?.get("actor_id");
    let account = tx.query_opt("SELECT id FROM alt_accounts WHERE actor_id=$1", &[&audit])?;
    Ok(Doer {
        fact: match account {
            Some(row) => Actor::Account(row.get(0)),
            None => Actor::Principal(audit.clone()),
        },
        audit,
        operator: false,
    })
}

/// one more fact about `account`
pub(crate) fn record(
    tx: &mut Transaction<'_>,
    account: &str,
    event: &str,
    actor: &Actor,
    details: alt_json::Value,
) -> Result<()> {
    let time = integer(now(tx)?)?;
    tx.execute(
        "INSERT INTO alt_account_events(account,event,actor_kind,actor,details,occurred_at,recorded_at) VALUES($1,$2,$3,$4,$5,$6,$6)",
        &[&account, &event, &actor.kind(), &actor.name(), &Jsonb(details), &time],
    )?;
    Ok(())
}

/// The account `reference` names, by its id or by the login name it has now,
/// locked for the change that follows. One that is merged or closed is not
/// changed.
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
    let id: String = found.ok_or(Error::Precondition("unknown account"))?.get(0);
    open(tx, &id)?;
    Ok(id)
}

/// The id of the account `reference` names, by its id or by the login name it
/// has now, without a lock on it.
pub(crate) fn find(tx: &mut Transaction<'_>, reference: &str) -> Result<String> {
    let found = if reference.starts_with("acct_") {
        tx.query_opt("SELECT id FROM alt_accounts WHERE id=$1", &[&reference])?
    } else {
        tx.query_opt(
            "SELECT account FROM alt_names WHERE name=$1 AND retired_at IS NULL AND account IS NOT NULL",
            &[&reference],
        )?
    };
    Ok(found.ok_or(Error::Precondition("unknown account"))?.get(0))
}

/// Locks accounts in the order of their ids, whatever order they are named
/// in: two changes that each need the same two take them the same way round.
pub(crate) fn locked(tx: &mut Transaction<'_>, accounts: &[&str]) -> Result<()> {
    let accounts: Vec<String> = accounts.iter().map(|id| (*id).to_owned()).collect();
    tx.query(
        "SELECT id FROM alt_accounts WHERE id=ANY($1) ORDER BY id FOR UPDATE",
        &[&accounts],
    )?;
    Ok(())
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
