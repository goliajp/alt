//! Signing in over HTTP by a login name or an address, the one answer every
//! refusal of a sign-in gets, and where a password manager is sent to change a
//! password.
use super::*;
use alt_server_store::{AccountState, Authority};

const WRONG: &str = "not the password of anybody here";

/// an account of a person made by the administrator of the fixture, its login
/// name also its display name
pub(super) fn user(f: &mut Fixture, login: &str, administrator: bool) {
    f.store
        .create_local_user(&f.credential, login, login, PASSWORD, administrator)
        .unwrap();
}

/// An administrator account of the actor `actor`, which is also its login name:
/// the requests it makes in the browser are that actor's.
pub(super) fn administrator_of_actor(f: &mut Fixture, actor: &str) {
    let new = alt_server_store::NewAccount {
        kind: alt_server_store::AccountKind::Human,
        login_name: actor,
        display_name: actor,
        administrator: true,
        parent: None,
        password: Some(PASSWORD),
        reserved_name: false,
        principal: Some(actor),
    };
    f.store.create_account(Authority::Operator, &new).unwrap();
}
/// disables the account of `login`, beside another administrator that can act
pub(super) fn disabled(f: &mut Fixture, login: &str) {
    user(f, "another-administrator", true);
    let by = Authority::Operator;
    (f.store.set_account_state(by, login, AccountState::Disabled)).unwrap();
}
/// a service with the account `alice`, which has a primary address, another
/// verified one and one nobody verified, and the account `gone`, disabled
fn served(f: &mut Fixture) -> Running {
    user(f, "alice", false);
    user(f, "gone", false);
    let by = Authority::Operator;
    let store = &mut f.store;
    store.email_keys(Some(running::email_keys()));
    store
        .add_account_email(by, "alice", "primary@example.com", true)
        .unwrap();
    store
        .add_account_email(by, "alice", "other@example.com", true)
        .unwrap();
    store
        .add_account_email(by, "alice", "unverified@example.com", false)
        .unwrap();
    store
        .add_account_email(by, "gone", "gone@example.com", true)
        .unwrap();
    store
        .set_account_state(by, "gone", AccountState::Disabled)
        .unwrap();
    start(f)
}
/// status, headers but for those that differ by request, and body of a sign-in
fn answer(server: &Running, login: &str, password: &str) -> (u16, Vec<(String, String)>, String) {
    let body = json!({"login_name":login,"password":password});
    let response = send(
        server,
        "POST",
        "/web/login",
        None,
        Some(ORIGIN),
        None,
        Some(body),
    );
    let mut headers: Vec<(String, String)> = (response.headers_names().into_iter())
        .filter(|name| {
            !["date", "x-alt-trace-id", "set-cookie", "content-length"].contains(&name.as_str())
        })
        .map(|name| {
            (
                name.clone(),
                response.header(&name).unwrap_or_default().to_owned(),
            )
        })
        .collect();
    headers.sort();
    (response.status(), headers, response.into_string().unwrap())
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn the_login_name_and_every_verified_address_sign_in_over_http() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    for typed in [
        "alice",
        "ALICE",
        "primary@example.com",
        "Primary@Example.COM",
        "other@example.com",
    ] {
        let (status, _, body) = answer(&server, typed, PASSWORD);
        assert_eq!(status, 200, "{typed}: {body}");
        let session: Value = alt_json::from_str(&body).unwrap();
        assert_eq!(session["user"]["login_name"], "alice");
        // what the session tells of the account has no address in it
        assert!(!body.contains("example.com"), "{body}");
    }
    // each session keeps what the browser that signed in said it is
    let devices = (f.client())
        .query_one(
            "SELECT count(*),count(*) FILTER (WHERE device LIKE 'ureq/%') FROM alt_web_sessions",
            &[],
        )
        .unwrap();
    assert_eq!((devices.get::<_, i64>(0), devices.get::<_, i64>(1)), (5, 5));
    // the list an administrator reads has the primary address of each, and no other
    user(&mut f, "chief", true);
    let (cookie, _) = login(&server, "chief");
    let (status, users) = get(&server, "/web/users", &cookie);
    assert_eq!(status, 200);
    assert_eq!(users["items"].as_array().unwrap().len(), 3);
    let listed = users.to_string();
    assert!(listed.contains("primary@example.com") && listed.contains("gone@example.com"));
    assert!(
        !listed.contains("other@") && !listed.contains("unverified@"),
        "{users}"
    );
    assert!(
        users["items"][0]["id"]
            .as_str()
            .unwrap()
            .starts_with("acct_")
    );
    let (_, audit) = get(&server, "/web/instance/audit", &cookie);
    assert!(!audit.to_string().contains("example.com"), "{audit}");
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn every_refusal_of_a_sign_in_is_the_same_answer() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    let refusals = [
        ("nobody", PASSWORD),
        ("nobody@example.com", PASSWORD),
        ("alice", WRONG),
        ("primary@example.com", WRONG),
        ("unverified@example.com", PASSWORD),
        ("gone", PASSWORD),
        ("gone@example.com", PASSWORD),
        ("gone", WRONG),
    ];
    let first = answer(&server, refusals[0].0, refusals[0].1);
    assert_eq!(first.0, 401, "{first:?}");
    for (typed, password) in refusals {
        assert_eq!(answer(&server, typed, password), first, "{typed}");
    }
    let sessions: i64 = (f
        .client()
        .query_one("SELECT count(*) FROM alt_web_sessions", &[]))
    .unwrap()
    .get(0);
    assert_eq!(sessions, 0);
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn a_path_a_page_is_shown_at_is_answered_with_the_document_of_the_bundle() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    let agent = ureq::AgentBuilder::new().redirects(0).build();
    for page in [
        "/repos",
        "/reviews",
        "/settings/signin",
        "/admin/accounts",
        "/people/alice",
        "/repository",
        "/repository/files/develop/src/a%20b.rs",
        "/repository/commits/develop?path=src&author=alice",
        "/no-such-repository/records",
    ] {
        let sent = agent.get(&format!("{}{page}", server.url)).call().unwrap();
        assert_eq!(sent.status(), 200, "{page}");
        assert_eq!(
            sent.header("Content-Type"),
            Some("text/html; charset=utf-8")
        );
        assert!(sent.header("Content-Security-Policy").is_some(), "{page}");
        assert_eq!(
            sent.into_string().unwrap(),
            "<!doctype html><title>alt</title>"
        );
    }
    // asked for its headers only, a page says how long its document is and sends none of it
    let headers = agent.head(&format!("{}/repos", server.url)).call().unwrap();
    assert_eq!(headers.status(), 200);
    assert_eq!(headers.header("Content-Length"), Some("33"));
    assert_eq!(headers.into_string().unwrap(), "");
    // what is no page stays what it was: unknown, and never the document
    for other in [
        "/search",
        "/repos/extra",
        "/repository/unknown",
        "/assets/missing.js",
        "/device",
        "/a.b",
    ] {
        let refused = agent.get(&format!("{}{other}", server.url)).call();
        assert!(
            matches!(refused, Err(ureq::Error::Status(404, _))),
            "{other}"
        );
    }
    let posted = agent.post(&format!("{}/repos", server.url)).call();
    assert!(matches!(posted, Err(ureq::Error::Status(404, _))));
    // a service keeps its own answers under its first segment
    let service = agent.get(&format!("{}/web/session", server.url)).call();
    assert!(matches!(service, Err(ureq::Error::Status(401, _))));
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn a_password_manager_is_sent_to_the_settings_to_change_a_password() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    let agent = ureq::AgentBuilder::new().redirects(0).build();
    let address = format!("{}/.well-known/change-password", server.url);
    let sent = agent.get(&address).call().unwrap();
    assert_eq!(sent.status(), 303);
    assert_eq!(sent.header("Location"), Some("/settings/signin"));
    for refused in [
        agent.post(&address).call(),
        agent.get(&format!("{address}?next=elsewhere")).call(),
    ] {
        assert!(matches!(refused, Err(ureq::Error::Status(404, _))));
    }
}
