//! An address with a `user[:password]@` before its host.

use std::net::TcpListener;
use std::time::Duration;

use alt_wire_http::{BasicAuth, GitTransport, Service};

use super::spawn_one_shot_server;

/// A `user[:password]@` in the address is what the requests are authorized
/// with, percent-decoded, a user without a password with an empty one, and
/// is no part of the host they name. `with_auth` is taken over the address.
#[test]
fn the_user_and_password_of_an_address_are_its_credentials_and_not_its_host() {
    let asked = |address: &str, auth: Option<BasicAuth>| {
        let (base, rx) = spawn_one_shot_server(b"0000".to_vec());
        let host = base.strip_prefix("http://").unwrap().to_owned();
        let t = GitTransport::new(format!("http://{address}{host}/repo.git"));
        let t = match auth {
            Some(auth) => t.with_auth(auth),
            None => t,
        };
        let _ = t
            .info_refs(Service::UploadPack, u64::MAX)
            .expect("info_refs");
        let req = rx.recv_timeout(Duration::from_secs(5)).expect("request");
        assert_eq!(req.header("Host"), Some(host.as_str()));
        assert_eq!(req.path, "/repo.git/info/refs?service=git-upload-pack");
        req.header("Authorization").map(str::to_owned)
    };
    // base64 of "alice:p@ss" and of "alice:"
    let sent = asked("alice:p%40ss@", None);
    assert_eq!(sent.as_deref(), Some("Basic YWxpY2U6cEBzcw=="));
    assert_eq!(asked("alice@", None).as_deref(), Some("Basic YWxpY2U6"));
    assert_eq!(asked("", None), None);
    let given = BasicAuth {
        username: "alice".into(),
        token: "ghp_secret".into(),
    };
    assert_eq!(
        asked("bob:other@", Some(given)).as_deref(),
        Some("Basic YWxpY2U6Z2hwX3NlY3JldA==")
    );
}

/// An address that cannot be reached is named in the error without the
/// password it carries, and one whose password cannot be told from its host
/// is not named at all.
#[test]
fn an_error_names_no_password_of_the_address() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let said = |address: &str| {
        let t = GitTransport::new(format!("http://{address}@127.0.0.1:{port}/repo.git"));
        let refs = t.info_refs(Service::UploadPack, u64::MAX);
        let pushed = t.pushed_to().map_err(|e| e.to_string());
        (refs.expect_err("nothing listens").to_string(), pushed)
    };
    let (unreached, pushed) = said("alice:hunter2");
    assert!(
        unreached.contains(&format!("127.0.0.1:{port}")),
        "{unreached}"
    );
    assert!(!unreached.contains("hunter2"), "{unreached}");
    assert_eq!(pushed, Ok(format!("http://127.0.0.1:{port}/repo.git")));
    for address in ["alice:hun/ter2", "alice:hunter2%ff", "alice%0a:hunter2"] {
        let (refused, pushed) = said(address);
        assert!(refused.starts_with("transport: the address "), "{refused}");
        assert_eq!(pushed.unwrap_err(), refused);
        assert!(!refused.contains("ter2"), "{refused}");
    }
}
