//! The settings of an account over HTTP: who may ask, what is asked only after
//! the session proved to be the account, and that an address that is not
//! public is told to its account and to an administrator alone.
use super::*;
use alt_server_store::Authority;

/// a request of a signed-in browser that changes something: status and body
fn post(server: &Running, path: &str, session: &(String, Value), body: Value) -> (u16, Value) {
    let csrf = session.1["csrf"].as_str().unwrap();
    let sent = send(
        server,
        "POST",
        path,
        Some(&session.0),
        Some(ORIGIN),
        Some(csrf),
        Some(body),
    );
    (sent.status(), crate::database::json::body(sent))
}
fn aged(f: &Fixture) {
    (f.client())
        .batch_execute("UPDATE alt_web_sessions SET confirmed_at=confirmed_at-900000")
        .unwrap();
}
/// alice with a private primary address and a public one, mallory, and an administrator
fn served(f: &mut Fixture) -> Running {
    user(f, "alice", false);
    user(f, "mallory", false);
    user(f, "root-of-here", true);
    f.store.email_keys(Some(running::email_keys()));
    for (address, public) in [("private@example.com", false), ("shown@example.com", true)] {
        let by = Authority::Operator;
        (f.store.add_account_email(by, "alice", address, true)).unwrap();
        if public {
            (f.store.set_public_email(by, "alice", Some(address))).unwrap();
        }
    }
    start(f)
}
const OWN: [(&str, &str); 12] = [
    ("GET", "/web/account"),
    ("POST", "/web/account/display-name"),
    ("POST", "/web/account/login-name"),
    ("POST", "/web/account/confirm"),
    ("POST", "/web/account/password"),
    ("GET", "/web/account/emails"),
    ("POST", "/web/account/emails"),
    ("POST", "/web/account/emails/remove"),
    ("POST", "/web/account/emails/primary"),
    ("POST", "/web/account/emails/public"),
    ("POST", "/web/account/emails/attributes"),
    ("POST", "/web/sessions/revoke-others"),
];

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn the_settings_are_asked_signed_in_and_what_cannot_be_undone_after_a_proof() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    let alice = login(&server, "alice");
    let id = alice.1["user"]["id"].as_str().unwrap().to_owned();
    let verify = format!("/web/users/{id}/emails/verify");
    let administered = [
        ("GET", "/web/users"),
        ("GET", "/web/users/unverified-emails"),
        ("POST", verify.as_str()),
    ];
    // nobody who is not signed in is answered, and nobody without the proof against forgery
    for (method, path) in OWN.iter().chain(&administered) {
        let body = (*method == "POST").then(|| json!({}));
        let origin = body.is_some().then_some(ORIGIN);
        let anonymous = send(&server, method, path, None, origin, None, body.clone());
        assert!([401, 403].contains(&anonymous.status()), "{method} {path}");
        if *method == "POST" {
            let forged = send(&server, method, path, Some(&alice.0), origin, None, body);
            assert_eq!(forged.status(), 403, "{method} {path}");
        }
    }
    // an account that is no administrator is shown no account but itself
    assert_eq!(get(&server, "/web/users", &alice.0).0, 403);
    assert_eq!(
        get(&server, "/web/users/unverified-emails", &alice.0).0,
        403
    );
    let address = json!({"email":"private@example.com"});
    assert_eq!(post(&server, &verify, &alice, address).0, 403);
    assert_eq!(get(&server, "/web/account/x", &alice.0).0, 409);

    let (status, own) = get(&server, "/web/account", &alice.0);
    assert_eq!((status, &own["account"]["id"]), (200, &json!(id)));
    assert_eq!(own["confirmation"], json!(["password"]));
    // what the session did not prove itself for a while ago is answered 428, and nothing is done
    aged(&f);
    for (path, body) in [
        ("/web/account/login-name", json!({"login_name":"alice-b"})),
        (
            "/web/account/password",
            json!({"new_password":"the next password of alice"}),
        ),
        ("/web/account/emails", json!({"email":"new@example.com"})),
        (
            "/web/account/emails/remove",
            json!({"email":"shown@example.com","release":false}),
        ),
        (
            "/web/account/emails/primary",
            json!({"email":"shown@example.com"}),
        ),
        ("/web/account/emails/public", json!({"email":null})),
        (
            "/web/account/emails/attributes",
            json!({"email":"shown@example.com","attributes":false}),
        ),
        ("/web/sessions/revoke-others", json!({})),
    ] {
        let (status, told) = post(&server, path, &alice, body);
        assert_eq!(
            (status, &told["code"]),
            (428, &json!("precondition_failed")),
            "{path}"
        );
    }
    assert_eq!(
        get(&server, "/web/account/emails", &alice.0)
            .1
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // the name it is shown by is changed without one
    let named = json!({"display_name":"Alice of Example"});
    let (status, told) = post(&server, "/web/account/display-name", &alice, named);
    assert_eq!(
        (status, &told["display_name"]),
        (200, &json!("Alice of Example"))
    );

    // a wrong password proves nothing, another way to prove is none here, the password does
    let prove = |password: &str, method: &str| {
        let body = json!({"method":method,"password":password});
        post(&server, "/web/account/confirm", &alice, body)
    };
    assert_eq!(prove("not the password of alice", "password").0, 403);
    assert_eq!(prove(PASSWORD, "passkey").0, 409);
    let (status, proved) = prove(PASSWORD, "password");
    assert_eq!(status, 200);
    let own = get(&server, "/web/account", &alice.0).1;
    assert_eq!(
        own["confirmed_until_unix_ms"],
        proved["confirmed_until_unix_ms"]
    );

    // what it is refused for, it is told
    for (path, body, why) in [
        (
            "/web/account/login-name",
            json!({"login_name":"mallory"}),
            "login name is taken",
        ),
        (
            "/web/account/login-name",
            json!({"login_name":"admin"}),
            "login name is reserved",
        ),
        (
            "/web/account/emails/remove",
            json!({"email":"private@example.com","release":false}),
            "the primary address stays: make another address the primary one first",
        ),
        (
            "/web/account/password",
            json!({"new_password":"short"}),
            "password: 12 characters at least, and 1024 bytes at most",
        ),
    ] {
        let (status, told) = post(&server, path, &alice, body);
        assert_eq!((status, &told["message"]), (409, &json!(why)), "{path}");
    }
    let renamed = json!({"login_name":"alice-b"});
    let (status, told) = post(&server, "/web/account/login-name", &alice, renamed);
    assert_eq!((status, &told["login_name"]), (200, &json!("alice-b")));

    // the password is changed by the one it has: the other session ends, this one stays
    let elsewhere = login(&server, "alice-b");
    aged(&f);
    let next = "the next password of alice";
    let wrong = json!({"current_password":"not the password","new_password":next});
    assert_eq!(post(&server, "/web/account/password", &alice, wrong).0, 403);
    let change = json!({"current_password":PASSWORD,"new_password":next});
    assert_eq!(
        post(&server, "/web/account/password", &alice, change).0,
        200
    );
    assert_eq!(get(&server, "/web/account", &alice.0).0, 200);
    assert_eq!(get(&server, "/web/session", &elsewhere.0).0, 401);
    // the sessions it is signed in with say what signed in, and the others end at once
    let (_, sessions) = get(&server, "/web/sessions", &alice.0);
    let shown = sessions.as_array().unwrap();
    assert_eq!(shown.len(), 1);
    assert!(shown[0]["device"].as_str().unwrap().starts_with("ureq"));
    assert!(shown[0]["last_used_at_unix_ms"].is_string() && shown[0]["current"] == true);
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn an_address_that_is_not_public_is_told_to_its_account_and_to_an_administrator_alone() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    let (alice, mallory, root) = (
        login(&server, "alice"),
        login(&server, "mallory"),
        login(&server, "root-of-here"),
    );
    let id = alice.1["user"]["id"].as_str().unwrap().to_owned();
    let private = "private@example.com";
    let text = |value: &Value| alt_json::to_string(value).unwrap();
    // its account reads every address it has; the session tells none
    let own = get(&server, "/web/account/emails", &alice.0).1;
    assert!(text(&own).contains(private) && !text(&alice.1).contains("example.com"));
    // alice adds one that waits: the administrator is shown it, and her primary one
    let waiting = json!({"email":"waiting@example.com"});
    assert_eq!(
        post(&server, "/web/account/emails", &alice, waiting.clone()).0,
        200
    );
    let users = get(&server, "/web/users", &root.0).1;
    let unverified = get(&server, "/web/users/unverified-emails", &root.0).1;
    assert!(text(&users).contains(private));
    assert_eq!(unverified[0]["email"], "waiting@example.com");
    assert_eq!(unverified[0]["account"], json!(id));

    // Everything another account can ask, signed in: none of it has the
    // address, in an answer or in a refusal. What she shows to everyone is hers to show.
    let mut told = String::new();
    for (method, path) in OWN {
        if method == "GET" {
            told += &text(&get(&server, path, &mallory.0).1);
        }
    }
    for path in [
        "/web/session",
        "/web/sessions",
        "/web/users",
        "/web/users/unverified-emails",
        "/web/repositories",
        "/web/inbox",
        "/web/instance",
        "/web/instance/audit",
        "/web/client-credentials",
        "/web/delegations",
    ] {
        told += &text(&get(&server, path, &mallory.0).1);
        let anonymous = send(&server, "GET", path, None, None, None, None);
        told += &anonymous.into_string().unwrap();
    }
    // she tries the address as her own: each refusal says the same as for an address of nobody
    for (path, body) in [
        (
            "/web/account/emails/remove",
            json!({"email":private,"release":true}),
        ),
        ("/web/account/emails/primary", json!({"email":private})),
        ("/web/account/emails/public", json!({"email":private})),
        (
            "/web/account/emails/attributes",
            json!({"email":private,"attributes":false}),
        ),
    ] {
        let hers = post(&server, path, &mallory, body.clone());
        let mut nobody = body;
        nobody["email"] = json!("nobody@example.com");
        assert_eq!(hers, post(&server, path, &mallory, nobody), "{path}");
        told += &text(&hers.1);
    }
    // added unverified, it is taken like any other and says nothing of whose it is
    let adds = |email: &str| {
        post(
            &server,
            "/web/account/emails",
            &mallory,
            json!({"email":email}),
        )
    };
    let (hers, nobody) = (adds(private), adds("nobody@example.com"));
    assert_eq!((hers.0, nobody.0), (200, 200));
    assert!(!told.contains("example.com"), "{told}");
    // the audit of the instance, which the administrator reads, names addresses by digests alone
    let audit = text(&get(&server, "/web/instance/audit", &root.0).1);
    assert!(
        audit.contains("account.email_add") && !audit.contains("example.com"),
        "{audit}"
    );

    // the administrator verifies what waits, and she cannot verify it herself
    let verify = format!("/web/users/{id}/emails/verify");
    assert_eq!(post(&server, &verify, &mallory, waiting.clone()).0, 403);
    assert_eq!(post(&server, &verify, &root, waiting).0, 200);
    assert_eq!(
        get(&server, "/web/users/unverified-emails", &root.0)
            .1
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let state = format!("/web/users/{id}/state");
    let (status, told) = post(&server, &state, &root, json!({"state":"read_only"}));
    assert_eq!((status, &told["state"]), (200, &json!("read_only")));
    assert_eq!(
        post(&server, &state, &mallory, json!({"state":"active"})).0,
        403
    );
    assert_eq!(post(&server, &state, &root, json!({"state":"gone"})).0, 409);
}
