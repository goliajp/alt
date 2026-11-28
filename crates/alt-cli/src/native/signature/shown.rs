//! What the account signed in to a server shows of itself, offered to whoever
//! has named no author: the name and the address that account shows to
//! everyone. Nothing is written to the configuration by it.
use alt_remote_protocol::PublicIdentity;
use std::path::Path;

/// `value` as one word of a shell command, whatever it has in it
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// what a refusal says of `identity`, which the account at `origin` shows
fn offered(origin: &str, identity: Option<&PublicIdentity>) -> String {
    let Some(identity) = identity else {
        return format!(
            "\nThe credential ALT_SERVER_CREDENTIAL names is of no account at {origin}: it shows no name to commit with.\n"
        );
    };
    let name = super::clean(&identity.name).unwrap_or_else(|| identity.login_name.clone());
    let name = format!("  alt config user.name {}\n", quoted(&name));
    match &identity.email {
        Some(email) => format!(
            "\nYour account {} at {origin} shows this name and this address to everyone:\n\n{name}  alt config user.email {}\n",
            identity.login_name,
            quoted(email)
        ),
        None => format!(
            "\nYour account {} at {origin} shows this name to everyone, and no address: choose a public address in its settings, or one to commit with yourself:\n\n{name}",
            identity.login_name
        ),
    }
}

/// What to add to the refusal of a commit nobody is named for. Where
/// `ALT_SERVER_CREDENTIAL` names the file `alt auth login` saved, the server
/// of that credential is asked what its account shows; where it names none,
/// nothing is added. A server that does not answer is said to have not.
pub(super) fn hint() -> String {
    let Some(path) = std::env::var_os("ALT_SERVER_CREDENTIAL") else {
        return String::new();
    };
    match crate::auth::public_identity(Path::new(&path)) {
        Ok((origin, identity)) => offered(&origin, identity.as_ref()),
        Err(error) => format!(
            "\nWhat your account shows could not be read with the credential ALT_SERVER_CREDENTIAL names: {error}\n"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_account_shows_is_offered_as_commands_to_copy() {
        let shown = |name: &str, email: Option<&str>| PublicIdentity {
            login_name: "example-user".into(),
            name: name.into(),
            email: email.map(Into::into),
        };
        let both = offered(
            "https://alt.example.test",
            Some(&shown("Example User", Some("shown@example.com"))),
        );
        assert!(
            both.starts_with("\nYour account example-user at https://alt.example.test shows"),
            "{both}"
        );
        assert!(both.ends_with("\n\n  alt config user.name 'Example User'\n  alt config user.email 'shown@example.com'\n"), "{both}");
        // a name is one word of the command, whatever it has in it
        let quote = offered("o", Some(&shown("It's $HOME `x`", Some("a@example.com"))));
        assert!(
            quote.contains("  alt config user.name 'It'\\''s $HOME `x`'\n"),
            "{quote}"
        );
        // an account that shows no address is offered its name alone
        let name = offered("o", Some(&shown("Example User", None)));
        assert!(
            name.ends_with("\n\n  alt config user.name 'Example User'\n")
                && !name.contains("user.email"),
            "{name}"
        );
        assert!(name.contains("and no address"), "{name}");
        // a name git would write nothing of gives way to the login name
        let bare = offered("o", Some(&shown("<>", Some("a@example.com"))));
        assert!(
            bare.contains("  alt config user.name 'example-user'\n"),
            "{bare}"
        );
        assert!(offered("o", None).contains("is of no account at o"));
    }
}
