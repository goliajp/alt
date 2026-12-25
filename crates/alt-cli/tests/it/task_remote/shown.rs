//! A commit nobody is named for is refused with what the account signed in to
//! the service shows of itself, as commands to copy: in a repository connected
//! to the service, by the credential the last login there saved. Where there
//! is nothing to offer nothing is said, and nobody waits for a service.
use super::*;
use alt_remote_protocol::{
    PrincipalInfo, PublicIdentity, PublicIdentityResponse, login::SavedCredential,
};
use alt_server_store::{AccountKind, Authority, NewAccount};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use crate::scan_daemon::{Stop, daemon_pid};

mod beside_daemon;

/// `alt` in `root` with nothing that names an author, and what it said. What
/// the user's logins saved is read beside `root`, in `config`.
fn unnamed(root: &Path, credential: Option<&Path>, args: &[&str]) -> (bool, String) {
    asked(root, credential, args, false)
}
/// [`unnamed`], through the daemon of the repository where `daemon`: one
/// that stays until [`started`] ends it, however long a command takes
fn asked(root: &Path, credential: Option<&Path>, args: &[&str], daemon: bool) -> (bool, String) {
    let mut alt = crate::alt_command();
    alt.current_dir(root).args(args);
    match daemon {
        true => alt
            .env_remove("ALT_NO_DAEMON")
            .env_remove("ALT_DAEMON_IDLE_MS"),
        false => alt.env("ALT_NO_DAEMON", "1"),
    };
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
    match credential {
        Some(credential) => alt.env("ALT_SERVER_CREDENTIAL", credential),
        None => alt.env_remove("ALT_SERVER_CREDENTIAL"),
    };
    let output = alt.output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.success(), said)
}

/// The daemon a command through one has just started in `root`, ended
/// when this is dropped: the next command there starts another.
fn started(root: &Path) -> Stop {
    assert!(listens(root), "no daemon served the command");
    Stop(daemon_pid(root), false)
}

/// Whether the daemon of `root` takes a connection.
fn listens(root: &Path) -> bool {
    alt_os::socket::connect_at_once(&root.join(".alt/daemon.sock")).is_ok()
}

/// A service with the account `example-user` of the actor `alice`, which
/// shows a name and no address; a credential of hers and one of an actor
/// without an account; and a repository with a file staged.
struct Signed {
    server: Server,
    temp: crate::scene::Scene,
    own: PathBuf,
    bare: PathBuf,
    work: PathBuf,
}

/// a credential file `name` under `root` of the token of `actor` at `origin`
fn credential(
    root: &Path,
    receipt_key: &str,
    (name, token, actor, origin): (&str, &str, &str, &str),
) -> PathBuf {
    let credential = SavedCredential {
        version: 1,
        origin: origin.to_owned(),
        installation_id: "installation".into(),
        receipt_public_key: receipt_key.to_owned(),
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
    let file = root.join(name);
    std::fs::write(&file, alt_json::to_vec(&credential).unwrap()).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    file
}

/// A service that takes one connection, and says `after` it was asked that the
/// account of whoever asks shows the name `Slow User`.
struct Slow {
    origin: String,
    serving: std::thread::JoinHandle<()>,
}
/// The first connection to `listener`, however busy the machine is: a command that
/// asks nobody is not waited for without end.
fn accepted(listener: &std::net::TcpListener) -> std::net::TcpStream {
    let long = Duration::from_secs(300);
    listener.set_nonblocking(true).unwrap();
    let until = std::time::Instant::now() + long;
    loop {
        match listener.accept() {
            Ok((asked, _)) => {
                asked.set_nonblocking(false).unwrap();
                asked.set_read_timeout(Some(long)).unwrap();
                return asked;
            }
            Err(error) => assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock, "{error}"),
        }
        assert!(std::time::Instant::now() < until, "nobody asked");
        std::thread::sleep(Duration::from_millis(5));
    }
}
impl Slow {
    fn new(after: Duration) -> Slow {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let serving = std::thread::spawn(move || {
            let mut asked = accepted(&listener);
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                asked.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap();
            assert!(head.starts_with("GET /v1/identity "), "{head}");
            if !after.is_zero() {
                asked.set_read_timeout(Some(after)).unwrap();
                // a command that has ended is answered nothing
                if matches!(asked.read(&mut [0]), Ok(0)) {
                    return;
                }
            }
            let identity = PublicIdentity {
                login_name: Some("slow-user".into()),
                name: "Slow User".into(),
                email: None,
            };
            let shown = PublicIdentityResponse {
                identity: Some(identity),
            };
            let body = alt_json::to_vec(&shown).unwrap();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            // the command may end as this is written
            let _ = asked.write_all(&[head.as_bytes(), &body].concat());
        });
        Slow { origin, serving }
    }
    /// that it was asked, and by a request as it is to be
    fn asked(self) {
        self.serving.join().unwrap();
    }
}

impl Signed {
    fn new() -> Self {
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
            (server.store)
                .add_account_email(by, "example-user", address, true)
                .unwrap();
        }
        let temp = crate::scene::Scene::new();
        let key = server.receipt_key();
        let own = ("own.json", &*server.token, "alice", &*server.url);
        let bare = ("bare.json", &*server.bob, "bob", &*server.url);
        let (own, bare) = (
            credential(temp.path(), &key, own),
            credential(temp.path(), &key, bare),
        );
        let work = temp.path().join("work");
        std::fs::create_dir(&work).unwrap();
        assert!(unnamed(&work, None, &["init"]).0);
        std::fs::write(work.join("file"), "content\n").unwrap();
        assert!(unnamed(&work, None, &["add", "file"]).0);
        Signed {
            server,
            temp,
            own,
            bare,
            work,
        }
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by closing gate"]
fn a_commit_nobody_is_named_for_is_offered_what_the_account_shows_at_the_service() {
    let Signed {
        mut server,
        temp,
        own,
        bare,
        work,
    } = Signed::new();
    let (by, receipt_key) = (Authority::Operator, server.receipt_key());
    let saved = |name: &str, token: &str, actor: &str, origin: &str| {
        credential(temp.path(), &receipt_key, (name, token, actor, origin))
    };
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

    // A service that is slow to say it is waited for two seconds, and nothing
    // is said of it. How long the whole command takes tells how busy the
    // machine is: what tells that it waited no longer is that an answer which
    // came later was not used, where the same one given at once is.
    let late = Duration::from_secs(5);
    for (after, used) in [(Duration::ZERO, true), (late, false)] {
        let service = Slow::new(after);
        let origin = service.origin.clone();
        let unanswered = saved("slow.json", &server.token, "alice", &origin);
        let asked = std::time::Instant::now();
        let (made, said) = unnamed(&work, Some(&unanswered), &commit);
        let waited = asked.elapsed();
        service.asked();
        assert!(!made, "{said}");
        let offered = said.contains("alt config user.name 'Slow User'\n");
        assert!(offered == used && plain(&said), "{said}");
        assert_eq!(said.contains(&origin), used, "{said}");
        assert!(used || waited >= Duration::from_secs(2), "{waited:?}");
    }

    // the commands as they were offered name her, and the commit is made
    assert!(unnamed(&work, None, &["config", "user.name", "Example User"]).0);
    assert!(unnamed(&work, None, &["config", "user.email", "shown@example.com"]).0);
    let (made, said) = unnamed(&work, None, &commit);
    assert!(made, "{said}");
}

/// The credential a caller names is the caller's where the daemon of the
/// repository runs the command, whatever the daemon was started with.
#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by closing gate"]
fn the_credential_a_caller_names_is_asked_with_whichever_the_daemon_was_started_with() {
    let Signed {
        server,
        temp: _temp,
        own,
        bare,
        work,
    } = Signed::new();
    let commit = ["commit", "-m", "first"];
    let offered = |said: &str| said.contains("\n  alt config user.name 'Example User'\n");
    let plain = |said: &str| {
        said.contains("alt config user.name \"Your Name\"") && !said.contains(&server.url)
    };
    // a daemon started by a caller that names each credential, then callers that name the other and none
    for (theirs, hers) in [(&bare, false), (&own, true)] {
        let (made, said) = asked(&work, Some(theirs), &commit, true);
        let daemon = started(&work);
        assert!(!made && offered(&said) == hers, "{said}");
        let (_, said) = asked(&work, Some(&own), &commit, true);
        assert!(offered(&said), "{said}");
        let (_, said) = asked(&work, Some(&bare), &commit, true);
        assert!(plain(&said), "{said}");
        let (_, said) = asked(&work, None, &commit, true);
        assert!(plain(&said), "{said}");
        assert_eq!(daemon_pid(&work), daemon.0, "another daemon was started");
        assert!(listens(&work), "the daemon is gone");
    }
}
