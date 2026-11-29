//! What a text an operator or an administrator writes names: an account, or an
//! actor that tokens and grants are issued to and that has no account. One
//! text names one of them and never two. Where it could be read both ways it is
//! refused with both named, and whoever wrote it says which was meant.
use super::{login_name, open};
use crate::database::Transaction;
use crate::{Error, Result};

/// what a reference names
pub(crate) enum Named {
    /// an account, by its id, and what it is called on the protocol
    Account { id: String, actor: String },
    /// an actor that has no account
    Actor(String),
}

type Found = Option<(String, String)>;

fn account(found: Option<alt_pg::Row>) -> Found {
    found.map(|row| (row.get(0), row.get(1)))
}
fn by_id(tx: &mut Transaction<'_>, id: &str) -> Result<Found> {
    let found = "SELECT id,actor_id FROM alt_accounts WHERE id=$1";
    Ok(account(tx.query_opt(found, &[&id])?))
}
/// the account that goes by the login name now
fn by_name(tx: &mut Transaction<'_>, name: &str) -> Result<Found> {
    let found = "SELECT a.id,a.actor_id FROM alt_accounts a JOIN alt_names n ON n.account=a.id WHERE n.name=$1 AND n.retired_at IS NULL";
    Ok(account(tx.query_opt(found, &[&name])?))
}
fn by_actor(tx: &mut Transaction<'_>, actor: &str) -> Result<Found> {
    let found = "SELECT id,actor_id FROM alt_accounts WHERE actor_id=$1";
    Ok(account(tx.query_opt(found, &[&actor])?))
}
/// Whether a token or a grant was ever issued to the text. The credentials
/// themselves do not say: one that ended is removed after a time.
fn issued(tx: &mut Transaction<'_>, actor: &str) -> Result<bool> {
    let found = "SELECT EXISTS(SELECT 1 FROM alt_issued_actors WHERE actor_id=$1)";
    Ok(tx.query_one(found, &[&actor])?.get(0))
}

/// A token or a grant is issued to `actor`: the text is kept as one that was.
pub(crate) fn issued_to(tx: &mut Transaction<'_>, actor: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO alt_issued_actors(actor_id,first_at) VALUES($1,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ON CONFLICT(actor_id) DO NOTHING",
        &[&actor],
    )?;
    Ok(())
}

/// What the first token of an instance is issued to: an actor, by the text it
/// is called on the protocol, held to what every other actor is held to.
pub(crate) fn first_actor(tx: &mut Transaction<'_>, actor: &str) -> Result<()> {
    actor_of(tx, &format!("principal:{actor}")).map(drop)
}

const UNKNOWN: Error = Error::Precondition("unknown account");

/// An actor without an account goes by a text that does not read as an
/// account id and is not the name the audit keeps for the operator. One that
/// nothing was issued to yet is, besides, nobody's login name, now or before:
/// no new actor comes to go by the name of an account.
fn actor_without_account(tx: &mut Transaction<'_>, text: &str) -> Result<Named> {
    if text.starts_with("acct_") {
        return Err(UNKNOWN);
    }
    crate::store::not_the_operator(text)?;
    let named = "SELECT EXISTS(SELECT 1 FROM alt_names WHERE name=$1)";
    if !issued(tx, text)? && tx.query_one(named, &[&text])?.get(0) {
        return Err(Error::Precondition(
            "this text is the login name of an account: no other actor goes by it",
        ));
    }
    Ok(Named::Actor(text.to_owned()))
}

/// What `reference` names. `id:`, `name:` and `principal:` before the text say
/// how it is meant: the id of an account, the login name an account has now,
/// or what an actor is called on the protocol. Without one of them the text is
/// whichever of the three it is, and refused where it is two of them.
pub(crate) fn named(tx: &mut Transaction<'_>, reference: &str) -> Result<Named> {
    let found = |found: Found| found.map(|(id, actor)| Named::Account { id, actor });
    if let Some(id) = reference.strip_prefix("id:") {
        return found(by_id(tx, id)?).ok_or(UNKNOWN);
    }
    if let Some(name) = reference.strip_prefix("name:") {
        return found(by_name(tx, name)?).ok_or(UNKNOWN);
    }
    if let Some(actor) = reference.strip_prefix("principal:") {
        return match found(by_actor(tx, actor)?) {
            Some(account) => Ok(account),
            None => actor_without_account(tx, actor),
        };
    }
    if reference.starts_with("acct_") {
        return found(by_id(tx, reference)?).ok_or(UNKNOWN);
    }
    let (name, actor) = (by_name(tx, reference)?, by_actor(tx, reference)?);
    let other = match (&name, &actor) {
        (Some(name), Some(actor)) if name.0 != actor.0 => {
            format!("the actor of account {}", actor.0)
        }
        (Some(_), None) if issued(tx, reference)? => {
            "an actor without an account that tokens or grants were issued to".to_owned()
        }
        (Some(_), _) => return Ok(found(name).expect("matched")),
        (None, Some(_)) => return Ok(found(actor).expect("matched")),
        (None, None) => return actor_without_account(tx, reference),
    };
    Err(Error::Ambiguous(format!(
        "{reference} is the login name of account {} and {other}: write name:{reference} or principal:{reference}",
        name.expect("matched").0
    )))
}

/// The account `reference` names, locked for the change that follows. One
/// that is merged or closed is not changed.
pub(crate) fn resolve(tx: &mut Transaction<'_>, reference: &str) -> Result<String> {
    let id = find(tx, reference)?;
    super::locked(tx, &[&id])?;
    open(tx, &id)?;
    Ok(id)
}

/// the id of the account `reference` names, without a lock on it
pub(crate) fn find(tx: &mut Transaction<'_>, reference: &str) -> Result<String> {
    match named(tx, reference)? {
        Named::Account { id, .. } => Ok(id),
        Named::Actor(_) => Err(UNKNOWN),
    }
}

/// What a grant or a token is issued to where it is asked for `reference`:
/// what the account it names is called on the protocol, or the text of an
/// actor without an account.
pub(crate) fn actor_of(tx: &mut Transaction<'_>, reference: &str) -> Result<String> {
    match named(tx, reference)? {
        Named::Account { id, actor } => {
            open(tx, &id)?;
            Ok(actor)
        }
        Named::Actor(actor) => Ok(actor),
    }
}

/// A login name that is taken now is no text another identity goes by: not
/// what another account is called on the protocol, and not what tokens or
/// grants were issued to. `actor` is what the account that takes the name is
/// called itself.
pub(crate) fn name_of_one(tx: &mut Transaction<'_>, name: &str, actor: &str) -> Result<()> {
    login_name(name)?;
    if name != actor && (by_actor(tx, name)?.is_some() || issued(tx, name)?) {
        return Err(Error::Precondition(
            "login name is what another actor goes by: its tokens and grants are not this account's",
        ));
    }
    Ok(())
}

/// An account is made of an actor that is nobody's login name but its own.
pub(crate) fn actor_of_one(tx: &mut Transaction<'_>, actor: &str, name: &str) -> Result<()> {
    let named = "SELECT EXISTS(SELECT 1 FROM alt_names WHERE name=$1)";
    if actor != name && tx.query_one(named, &[&actor])?.get(0) {
        return Err(Error::Precondition(
            "this actor is the login name of another account",
        ));
    }
    Ok(())
}
