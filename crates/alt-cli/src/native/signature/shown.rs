//! What the account signed in to a server shows of itself, offered to whoever
//! has named no author in a repository connected to that server: the name and
//! the address that account shows to everyone. Nothing is written to the
//! configuration by it.
use alt_remote_protocol::PublicIdentity;
use std::path::Path;

/// `value` as one word of a shell command, whatever it has in it
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// what a refusal says of `identity`, which the account at `origin` shows
fn offered(origin: &str, identity: &PublicIdentity) -> String {
    let account = match &identity.login_name {
        Some(login) => format!("Your account {login} at {origin}"),
        None => format!("Your account at {origin}"),
    };
    let name = super::clean(&identity.name).or_else(|| identity.login_name.clone());
    let name = name.map(|name| format!("  alt config user.name {}\n", quoted(&name)));
    let name = name.unwrap_or_default();
    match &identity.email {
        Some(email) => format!(
            "\n{account} shows this name and this address to everyone:\n\n{name}  alt config user.email {}\n",
            quoted(email)
        ),
        None => format!(
            "\n{account} shows this name to everyone, and no address: choose a public address in its settings, or one to commit with yourself:\n\n{name}"
        ),
    }
}

/// What to add to the refusal of a commit nobody is named for in the
/// repository of `alt_dir`: what the account signed in to a server the
/// repository is connected to shows of itself, as
/// [`crate::auth::shown_identity`] finds it. Where it finds none, nothing is
/// added, and nothing is said of why.
pub(super) fn hint(alt_dir: &Path) -> String {
    match crate::auth::shown_identity(alt_dir) {
        Some((origin, identity)) => offered(&origin, &identity),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_account_shows_is_offered_as_commands_to_copy() {
        let shown = |name: &str, email: Option<&str>| PublicIdentity {
            login_name: Some("example-user".into()),
            name: name.into(),
            email: email.map(Into::into),
        };
        let both = offered(
            "https://alt.example.test",
            &shown("Example User", Some("shown@example.com")),
        );
        assert!(
            both.starts_with("\nYour account example-user at https://alt.example.test shows"),
            "{both}"
        );
        assert!(both.ends_with("\n\n  alt config user.name 'Example User'\n  alt config user.email 'shown@example.com'\n"), "{both}");
        // a name is one word of the command, whatever it has in it
        let quote = offered("o", &shown("It's $HOME `x`", Some("a@example.com")));
        assert!(
            quote.contains("  alt config user.name 'It'\\''s $HOME `x`'\n"),
            "{quote}"
        );
        // an account that shows no address is offered its name alone
        let name = offered("o", &shown("Example User", None));
        assert!(
            name.ends_with("\n\n  alt config user.name 'Example User'\n")
                && !name.contains("user.email"),
            "{name}"
        );
        assert!(name.contains("and no address"), "{name}");
        // a name git would write nothing of gives way to the login name
        let bare = offered("o", &shown("<>", Some("a@example.com")));
        assert!(
            bare.contains("  alt config user.name 'example-user'\n"),
            "{bare}"
        );
        // an account that goes by no name any more is offered what it shows all the same
        let mut unnamed = shown("Example User", Some("a@example.com"));
        unnamed.login_name = None;
        let unnamed = offered("o", &unnamed);
        assert!(
            unnamed.starts_with("\nYour account at o shows this name and this address"),
            "{unnamed}"
        );
    }
}
