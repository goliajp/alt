//! An address that is not public, asked for over HTTP by everyone who may ask anything.
use super::settings::{OWN, post, served};
use super::*;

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
    assert_eq!(unverified["items"][0]["email"], "waiting@example.com");
    assert_eq!(unverified["items"][0]["account"], json!(id));
    assert_eq!(unverified["next"], Value::Null);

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
            "/web/account/emails/attributes-commits",
            json!({"email":private,"attributes_commits":false}),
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
    // and is answered the same for an account that is not there
    let nobody = format!("/web/users/acct_{}/emails/verify", "0".repeat(32));
    assert_eq!(
        post(&server, &nobody, &mallory, waiting.clone()),
        post(&server, &verify, &mallory, waiting.clone())
    );
    assert_eq!(post(&server, &nobody, &root, waiting.clone()).0, 409);
    assert_eq!(post(&server, &verify, &root, waiting).0, 200);
    assert_eq!(
        get(&server, "/web/users/unverified-emails", &root.0).1["items"]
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
