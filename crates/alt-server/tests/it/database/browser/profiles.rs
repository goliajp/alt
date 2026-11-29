//! What an account shows of itself over HTTP, to everyone who is signed in.
use super::settings::served;
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn an_account_shows_everyone_signed_in_its_names_and_the_address_it_chose() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    let (alice, mallory) = (login(&server, "alice"), login(&server, "mallory"));
    let id = alice.1["user"]["id"].as_str().unwrap().to_owned();
    let hers = json!({"account":{"id":id,"login_name":"alice","display_name":"alice","kind":"human","public_email":"shown@example.com","disabled":false}});
    for path in [
        "/web/accounts/alice".to_owned(),
        format!("/web/accounts/{id}"),
    ] {
        for session in [&alice, &mallory] {
            assert_eq!(
                get(&server, &path, &session.0),
                (200, hers.clone()),
                "{path}"
            );
        }
        let anonymous = send(&server, "GET", &path, None, None, None, None);
        assert_eq!(anonymous.status(), 401);
        assert!(!anonymous.into_string().unwrap().contains("alice"));
    }
    // an account that shows no address shows none, and nobody by a name is nobody
    let shown = get(&server, "/web/accounts/mallory", &alice.0).1;
    assert_eq!(shown["account"]["public_email"], Value::Null);
    for nobody in ["nobody-here", "acct_00000000000000000000000000000000"] {
        let path = format!("/web/accounts/{nobody}");
        assert_eq!(
            get(&server, &path, &mallory.0),
            (200, json!({"account":null}))
        );
    }
    // what is no name, and what begins as an id and is none
    for refused in [
        "Alice",
        "a.b",
        "-a",
        "private@example.com",
        "acct_x",
        "acct_",
    ] {
        let path = format!("/web/accounts/{refused}");
        assert_eq!(get(&server, &path, &mallory.0).0, 409, "{refused}");
    }
}
