//! A commit nobody is named for is refused with what the account signed in to
//! the service shows of itself, as commands to copy.
use super::*;
use alt_remote_protocol::{PrincipalInfo, login::SavedCredential};
use alt_server_store::{AccountKind, Authority, NewAccount};
use std::os::unix::fs::PermissionsExt;

/// `alt` in `root` with nothing that names an author, and what it said
fn unnamed(root: &Path, credential: Option<&Path>, args: &[&str]) -> (bool, String) {
    let mut alt = crate::alt_command();
    alt.current_dir(root).args(args).env("ALT_NO_DAEMON", "1");
    for named in [
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "EMAIL",
    ] {
        alt.env_remove(named);
    }
    if let Some(credential) = credential {
        alt.env("ALT_SERVER_CREDENTIAL", credential);
    }
    let output = alt.output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.success(), said)
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by closing gate"]
fn a_commit_nobody_is_named_for_is_offered_what_the_account_shows_at_the_service() {
    let mut server = Server::new();
    server.store.email_keys(Some(server::email_keys()));
    // the account of the actor the token of the fixture was issued to
    let account = NewAccount {
        kind: AccountKind::Human,
        login_name: "example-user",
        display_name: "Example User",
        administrator: true,
        parent: None,
        password: None,
        reserved_name: false,
        principal: Some("alice"),
    };
    let by = Authority::Operator;
    server.store.create_account(by, &account).unwrap();
    for address in ["private@example.com", "shown@example.com"] {
        (server
            .store
            .add_account_email(by, "example-user", address, true))
        .unwrap();
    }
    let temp = alt_os::temp::tempdir().unwrap();
    let saved = |name: &str, token: &str, actor: &str| {
        let credential = SavedCredential {
            version: 1,
            origin: server.url.clone(),
            installation_id: "installation".into(),
            receipt_public_key: server.receipt_key(),
            principal: PrincipalInfo {
                actor_id: actor.into(),
                attribution: Attribution {
                    kind: ActorKind::Human,
                    on_behalf_of: None,
                    delegation_id: None,
                    agent_session: None,
                },
            },
            access_token: token.into(),
            expires_at_unix_ms: future(),
            allow_loopback_http: true,
        };
        let file = temp.path().join(name);
        std::fs::write(&file, alt_json::to_vec(&credential).unwrap()).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        file
    };
    let (own, bare) = (
        saved("own.json", &server.token, "alice"),
        saved("bare.json", &server.bob, "bob"),
    );
    let work = temp.path().join("work");
    std::fs::create_dir(&work).unwrap();
    assert!(unnamed(&work, None, &["init"]).0);
    std::fs::write(work.join("file"), "content\n").unwrap();
    assert!(unnamed(&work, None, &["add", "file"]).0);
    let commit = ["commit", "-m", "first"];

    // without a credential the refusal is what it was
    let (made, said) = unnamed(&work, None, &commit);
    assert!(
        !made && said.contains("alt config user.name \"Your Name\""),
        "{said}"
    );
    assert!(
        !said.contains("Example User") && !said.contains(&server.url),
        "{said}"
    );
    // she shows a name and no address yet
    let (made, said) = unnamed(&work, Some(&own), &commit);
    assert!(!made, "{said}");
    assert!(
        said.contains(&format!(
            "Your account example-user at {} shows this name to everyone, and no address",
            server.url
        )) && said.contains("\n  alt config user.name 'Example User'\n")
            && !said.contains("example.com'"),
        "{said}"
    );
    (server
        .store
        .set_public_email(by, "example-user", Some("shown@example.com")))
    .unwrap();
    let (made, said) = unnamed(&work, Some(&own), &commit);
    assert!(!made, "{said}");
    assert!(
        said.contains(
            "\n  alt config user.name 'Example User'\n  alt config user.email 'shown@example.com'\n"
        ),
        "{said}"
    );
    // the address she does not show is offered to nobody, and nothing was written for her
    assert!(!said.contains("private@example.com"), "{said}");
    assert!(!unnamed(&work, None, &commit).0);
    // a credential of an actor without an account, and a file that is no credential
    let (_, said) = unnamed(&work, Some(&bare), &commit);
    assert!(
        said.contains("is of no account at") && !said.contains("Example User"),
        "{said}"
    );
    let (made, said) = unnamed(&work, Some(&temp.path().join("absent.json")), &commit);
    assert!(
        !made && said.contains("could not be read with the credential"),
        "{said}"
    );
    assert!(
        said.contains("alt config user.name \"Your Name\""),
        "{said}"
    );

    // the commands as they were offered name her, and the commit is made
    assert!(unnamed(&work, None, &["config", "user.name", "Example User"]).0);
    assert!(unnamed(&work, None, &["config", "user.email", "shown@example.com"]).0);
    let (made, said) = unnamed(&work, None, &commit);
    assert!(made, "{said}");
}
