//! A commit nobody is named for is refused with what the account signed in to
//! the service shows of itself, as commands to copy: in a repository connected
//! to the service, by the credential the last login there saved. Where there
//! is nothing to offer nothing is said, and nobody waits for a service.
use super::*;
use alt_remote_protocol::{PrincipalInfo, login::SavedCredential};
use alt_server_store::{AccountKind, Authority, NewAccount};
use std::os::unix::fs::PermissionsExt;

/// `alt` in `root` with nothing that names an author, and what it said. What
/// the user's logins saved is read beside `root`, in `config`.
fn unnamed(root: &Path, credential: Option<&Path>, args: &[&str]) -> (bool, String) {
    let mut alt = crate::alt_command();
    alt.current_dir(root).args(args).env("ALT_NO_DAEMON", "1");
    alt.env("XDG_CONFIG_HOME", root.parent().unwrap().join("config"));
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
    let receipt_key = server.receipt_key();
    let saved = |name: &str, token: &str, actor: &str, origin: &str| {
        let credential = SavedCredential {
            version: 1,
            origin: origin.to_owned(),
            installation_id: "installation".into(),
            receipt_public_key: receipt_key.clone(),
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
        saved("own.json", &server.token, "alice", &server.url),
        saved("bare.json", &server.bob, "bob", &server.url),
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
    // A credential of an actor without an account, and a file that is no
    // credential: there is nothing to offer, and the refusal is what it was.
    let plain = |said: &str| {
        said.contains("alt config user.name \"Your Name\"")
            && !said.contains("Example User")
            && !said.contains(&server.url)
    };
    for nothing in [bare, temp.path().join("absent.json")] {
        let (made, said) = unnamed(&work, Some(&nothing), &commit);
        assert!(!made && plain(&said), "{said}");
    }

    // Without the variable: what the last login at a service saved is noted
    // for the user by the origin of the service, and is asked with where the
    // repository is connected to that service, and nowhere else.
    let noted = temp.path().join("config/alt/credentials.json");
    std::fs::create_dir_all(noted.parent().unwrap()).unwrap();
    let note = |credential: &Path| {
        let said = alt_json::json!({"version":1,"credentials":{server.url.as_str():credential}});
        std::fs::write(&noted, alt_json::to_vec(&said).unwrap()).unwrap();
    };
    note(&own);
    let (made, said) = unnamed(&work, None, &commit);
    assert!(!made && plain(&said), "{said}");
    connect(&work, &server, &server.token, "origin");
    let (made, said) = unnamed(&work, None, &commit);
    assert!(!made, "{said}");
    assert!(
        said.contains(&format!(
            "Your account example-user at {} shows",
            server.url
        )) && said.contains(
            "\n  alt config user.name 'Example User'\n  alt config user.email 'shown@example.com'\n"
        ),
        "{said}"
    );
    // a login that is noted and whose file is gone, and no note at all
    note(&temp.path().join("absent.json"));
    let (made, said) = unnamed(&work, None, &commit);
    assert!(!made && plain(&said), "{said}");
    std::fs::remove_file(&noted).unwrap();
    let (made, said) = unnamed(&work, None, &commit);
    assert!(!made && plain(&said), "{said}");

    // A service that takes the connection and never answers is waited for two
    // seconds and no longer, and nothing is said of it.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", silent.local_addr().unwrap());
    let unanswered = saved("silent.json", &server.token, "alice", &origin);
    let asked = std::time::Instant::now();
    let (made, said) = unnamed(&work, Some(&unanswered), &commit);
    let waited = asked.elapsed();
    assert!(!made && plain(&said), "{said}");
    assert!(
        waited >= std::time::Duration::from_secs(2) && waited < std::time::Duration::from_secs(6),
        "{waited:?}"
    );
    drop(silent);

    // the commands as they were offered name her, and the commit is made
    assert!(unnamed(&work, None, &["config", "user.name", "Example User"]).0);
    assert!(unnamed(&work, None, &["config", "user.email", "shown@example.com"]).0);
    let (made, said) = unnamed(&work, None, &commit);
    assert!(made, "{said}");
}
