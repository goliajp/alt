//! Accounts: the id a person, an agent or a service has in this instance, the
//! names and addresses it goes by, and the facts of what was done to it. What a
//! credential, a session or a grant belongs to is an account; a name or an
//! address only leads to one.
use crate::database::Transaction;
use crate::store::{credential_row, integer, now, require_admin};
use crate::{Credential, Error, InstanceSpec, Jsonb, Result};
use alt_remote_protocol::DeploymentMode;

mod administered;
mod attributed;
mod change;
mod create;
pub(crate) mod emails;
mod ids;
mod keys;
mod lost_key;
mod named;
pub(crate) mod names;
mod profile;
mod read;
mod standing;
mod unverified;
mod verified;
pub use administered::{AdministeredAccount, UnverifiedEmail};
pub use attributed::{Attributed, Whose};
pub use create::NewAccount;
pub(crate) use create::display_name;
pub use emails::UNVERIFIED_EMAILS;
pub use ids::{EMAIL_RULE, email_address, login_name};
pub(crate) use ids::{migrated_name, new_id, unused};
pub use keys::{EmailKeyFile, EmailKeys};
pub use lost_key::LostEmailKey;
pub(crate) use named::{
    actor_of, actor_of_one, find, first_actor, issued_to, name_of_one, resolve,
};
pub use names::{RENAMED_WITHIN_MS, RENAMES};
pub use profile::Profile;
pub use read::{Account, AccountDetail, AccountEmail};
pub(crate) use read::{SELECT_ACCOUNT, account_of, current, emails_of};
pub(crate) use standing::{
    gone, of_actor, open, reads_only, shown, standing, standing_of, takes_agents,
};
pub use unverified::UNVERIFIED_EMAIL_MS;
pub(crate) use unverified::over as unverified_emails_over;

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

/// whose addresses are changed, and on whose word
#[derive(Clone, Copy)]
pub(crate) enum Changing<'a> {
    /// those of the account an administrator or the operator names
    Of(Authority<'a>, &'a str),
    /// those of the account of a browser session, by itself
    Own(&'a Credential, &'a alt_browser_auth::PublicOrigin),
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

/// Locks accounts in the order of their ids, whatever order they are named
/// in: two changes that each need the same two take them the same way round.
/// The lock keeps others from changing the account and nobody from writing a
/// fact that names it: whoever changes another account may have one to write
/// about this one, and would wait for it while this one waits for them.
pub(crate) fn locked(tx: &mut Transaction<'_>, accounts: &[&str]) -> Result<()> {
    let accounts: Vec<String> = accounts.iter().map(|id| (*id).to_owned()).collect();
    tx.query(
        "SELECT id FROM alt_accounts WHERE id=ANY($1) ORDER BY id FOR NO KEY UPDATE",
        &[&accounts],
    )?;
    Ok(())
}

/// What every transaction that changes accounts or their addresses begins
/// with: it reads what is committed as it goes, whatever the database or its
/// role would have a transaction do. The locks these changes take say who comes
/// first only so.
pub(crate) fn committed(tx: &mut Transaction<'_>) -> Result<()> {
    tx.execute("SET TRANSACTION ISOLATION LEVEL READ COMMITTED", &[])?;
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
