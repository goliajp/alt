//! The routes by which the account of a session reads and changes itself, and
//! by which an administrator is shown the accounts of the instance. No address
//! of anybody is in a path: an address comes in the body of the request.
use alt_server_store::{Error, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountRoute {
    Own,
    DisplayName,
    LoginName,
    /// the session proves once more that it is the account
    Confirm,
    Password,
    Emails,
    AddEmail,
    RemoveEmail,
    PrimaryEmail,
    PublicEmail,
    EmailAttributesCommits,
    RevokeOtherSessions,
    /// a page of the addresses that wait for an administrator to verify them, after a cursor
    UnverifiedEmails(String),
    /// an administrator verifies an address of the account of this id
    VerifyEmail(String),
    /// what the account of this id or login name shows of itself
    Profile(String),
}
impl AccountRoute {
    /// whether a password is checked or hashed for the request
    pub fn hashes(&self) -> bool {
        matches!(self, Self::Confirm | Self::Password)
    }
}

/// the route of `parts`, the segments of a path after `/web/`, where it is one of these
pub(super) fn parse(method: &str, parts: &[&str]) -> Result<Option<AccountRoute>> {
    use AccountRoute::*;
    Ok(Some(match (method, parts) {
        ("GET", ["account"]) => Own,
        ("POST", ["account", "display-name"]) => DisplayName,
        ("POST", ["account", "login-name"]) => LoginName,
        ("POST", ["account", "confirm"]) => Confirm,
        ("POST", ["account", "password"]) => Password,
        ("GET", ["account", "emails"]) => Emails,
        ("POST", ["account", "emails"]) => AddEmail,
        ("POST", ["account", "emails", "remove"]) => RemoveEmail,
        ("POST", ["account", "emails", "primary"]) => PrimaryEmail,
        ("POST", ["account", "emails", "public"]) => PublicEmail,
        ("POST", ["account", "emails", "attributes-commits"]) => EmailAttributesCommits,
        ("POST", ["sessions", "revoke-others"]) => RevokeOtherSessions,
        ("GET", ["users", "unverified-emails"]) => UnverifiedEmails(String::new()),
        ("POST", ["users", account, "emails", "verify"]) => {
            let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
            let id = account.strip_prefix("acct_");
            if !id.is_some_and(|id| id.len() == 32 && id.bytes().all(hex)) {
                return Err(Error::Precondition("account id"));
            }
            VerifyEmail((*account).into())
        }
        ("GET", ["accounts", account]) => {
            let name = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
            if account.len() > 64
                || !account
                    .bytes()
                    .all(|byte| name(byte) || b"-_".contains(&byte))
            {
                return Err(Error::Precondition("account name or id"));
            }
            Profile((*account).into())
        }
        _ => return Ok(None),
    }))
}
