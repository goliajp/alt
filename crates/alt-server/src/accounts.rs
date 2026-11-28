//! The operator actions on accounts. They are done by whoever has the database
//! and the receipt key of the instance, and need no credential. A password or an
//! address is read from standard input: it is in no argument, no variable of the
//! environment and no file.

use super::*;
use alt_server_store::{AccountKind, AccountState, Authority, NewAccount, Store};
use std::io::{IsTerminal, Read};

/// The one line standard input gives, of `limit` bytes at most, without the line
/// end. A terminal would show what is typed, and is refused.
pub(super) fn standard_input(limit: usize) -> Result<String> {
    let input = std::io::stdin();
    if input.is_terminal() {
        return Err(Error::Config(
            "standard input is a terminal: pipe the value in",
        ));
    }
    let mut raw = Vec::new();
    (input.lock().take(limit as u64 + 2))
        .read_to_end(&mut raw)
        .map_err(|_| Error::File)?;
    let value = String::from_utf8(raw).map_err(|_| Error::Config("standard input encoding"))?;
    let value = value.strip_suffix('\n').unwrap_or(&value);
    let value = value.strip_suffix('\r').unwrap_or(value);
    if value.is_empty() || value.len() > limit || value.contains('\n') {
        return Err(Error::Config(
            "standard input must be one line of the expected size",
        ));
    }
    Ok(value.to_owned())
}

const ADDRESS_BYTES: usize = 254;

/// A refusal of a change of an account, of a token or of a grant says what it
/// is for: the operator has to give another name, another address or another
/// password, or say which account or actor was meant.
pub(super) fn named<T>(done: alt_server_store::Result<T>) -> Result<T> {
    done.map_err(|error| match error {
        alt_server_store::Error::Precondition(why) => Error::Refused(why.into()),
        other => other.into(),
    })
}

/// What the action of `args` gives, where it is one of these.
pub(super) fn execute(args: &Args, store: &mut Store) -> Result<Option<Value>> {
    let by = Authority::Operator;
    let account = match &args.command {
        Action::AccountCreate(action::AccountCreate {
            login,
            display_name,
            kind,
            administrator,
            parent,
            no_password,
            reserved_name,
            principal,
        }) => {
            let kind = named(AccountKind::parse(kind))?;
            let password = match no_password {
                true => None,
                false => Some(standard_input(1024)?),
            };
            let new = NewAccount {
                kind,
                login_name: login,
                display_name,
                administrator: *administrator,
                parent: parent.as_deref(),
                password: password.as_deref(),
                reserved_name: *reserved_name,
                principal: principal.as_deref(),
            };
            named(store.create_account(by, &new))?
        }
        Action::AccountEmailAdd { account, verified } => {
            named(store.add_account_email(by, account, &standard_input(ADDRESS_BYTES)?, *verified))?
        }
        Action::AccountEmailVerify { account } => {
            named(store.verify_account_email(by, account, &standard_input(ADDRESS_BYTES)?))?
        }
        Action::AccountEmailPrimary { account } => {
            named(store.set_primary_email(by, account, &standard_input(ADDRESS_BYTES)?))?
        }
        Action::AccountEmailPublic { account, none } => {
            let address = match none {
                true => None,
                false => Some(standard_input(ADDRESS_BYTES)?),
            };
            named(store.set_public_email(by, account, address.as_deref()))?
        }
        Action::AccountKind {
            account,
            kind,
            parent,
        } => {
            let kind = named(AccountKind::parse(kind))?;
            named(store.set_account_kind(by, account, kind, parent.as_deref()))?
        }
        Action::AccountState { account, state } => {
            let state = named(AccountState::parse(state))?;
            named(store.set_account_state(by, account, state))?
        }
        Action::AccountList { after, limit } => {
            let limited = store.account_page(by, after, *limit as usize);
            let (items, next) = limited.map_err(|error| match error {
                alt_server_store::Error::Limit(_) => Error::Refused("--limit is 1 to 100".into()),
                other => other.into(),
            })?;
            return Ok(Some(json!({"accounts":items,"next":next})));
        }
        Action::AccountShow {
            account,
            private_emails,
        } => {
            let detail = named(store.account(by, account, *private_emails))?;
            return Ok(Some(alt_json::to_value(detail).map_err(|_| Error::Store)?));
        }
        Action::EmailKeyLost { number } => {
            let told = named(store.email_key_lost(*number))?;
            return Ok(Some(alt_json::to_value(told).map_err(|_| Error::Store)?));
        }
        Action::RecoverLocalAdministrator { account, reason } => {
            named(store.recover_local_administrator(account, &standard_input(1024)?, reason))?;
            return Ok(Some(
                json!({"account":account,"recovered":true,"old_credentials_revoked":true}),
            ));
        }
        _ => return Ok(None),
    };
    Ok(Some(json!({"account":account})))
}
