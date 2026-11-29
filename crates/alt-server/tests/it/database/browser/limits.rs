//! What an account does only so often, as HTTP answers it: refused with when
//! it may be done again, which is how it is told from every other refusal.
use super::settings::{post, served};
use super::*;

/// a change of a signed-in browser: its status, the seconds it is to wait where it is told, and what it said
fn changed(
    server: &Running,
    path: &str,
    session: &(String, Value),
    body: Value,
) -> (u16, Option<u64>, String) {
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
    let wait = sent
        .header("Retry-After")
        .map(|seconds| seconds.parse().unwrap());
    let status = sent.status();
    let told: Value = crate::database::json::body(sent);
    (
        status,
        wait,
        told["message"].as_str().unwrap_or_default().to_owned(),
    )
}

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn what_is_refused_for_how_often_it_was_done_says_when_it_may_be_done_again() {
    let mut f = Fixture::new();
    let server = served(&mut f);
    let alice = login(&server, "alice");
    let generic = "The request precondition is not satisfied; inspect its current state";

    // a login name twice in thirty days: the third time waits out the month
    for name in ["alice-b", "alice"] {
        let renamed = post(
            &server,
            "/web/account/login-name",
            &alice,
            json!({"login_name":name}),
        );
        assert_eq!((renamed.0, &renamed.1["login_name"]), (200, &json!(name)));
    }
    let (status, wait, said) = changed(
        &server,
        "/web/account/login-name",
        &alice,
        json!({"login_name":"alice-c"}),
    );
    assert_eq!((status, said.as_str()), (409, generic));
    assert!(
        wait.is_some_and(|wait| wait > 29 * 86_400 && wait <= 30 * 86_400),
        "{wait:?}"
    );
    // a refusal for anything else says what for, and no time
    let (status, wait, said) = changed(
        &server,
        "/web/account/login-name",
        &alice,
        json!({"login_name":"mallory"}),
    );
    assert_eq!(
        (status, wait, said.as_str()),
        (409, None, "login name is taken")
    );

    // ten proofs a minute: the eleventh says when, and is not told as a wrong password is
    for _ in 0..10 {
        let wrong = json!({"method":"password","password":"not the password of alice"});
        let (status, wait, _) = changed(&server, "/web/account/confirm", &alice, wrong);
        assert_eq!((status, wait), (403, None));
    }
    let right = json!({"method":"password","password":PASSWORD});
    let (status, wait, said) = changed(&server, "/web/account/confirm", &alice, right);
    assert_eq!((status, said.as_str()), (409, generic));
    assert!(
        wait.is_some_and(|wait| (1..=60).contains(&wait)),
        "{wait:?}"
    );
    // and she still signs in: the proofs of a session are counted apart from the sign-ins
    login(&server, "alice");

    // a password five times an hour: the sixth says when, to the hour
    let alice = login(&server, "alice");
    for change in 0..5 {
        let next = json!({"new_password":format!("the next password of alice {change}")});
        assert_eq!(post(&server, "/web/account/password", &alice, next).0, 200);
    }
    let sixth = json!({"new_password":"one password more than an hour takes"});
    let (status, wait, said) = changed(&server, "/web/account/password", &alice, sixth);
    assert_eq!((status, said.as_str()), (409, generic));
    assert!(
        wait.is_some_and(|wait| wait > 3_540 && wait <= 3_600),
        "{wait:?}"
    );
    // whether an address counts for commits is switched four times a day: the fifth says when
    let switch = |counts: bool| json!({"email":"private@example.com","attributes_commits":counts});
    let path = "/web/account/emails/attributes-commits";
    for counts in [false, true, false, true] {
        assert_eq!(post(&server, path, &alice, switch(counts)).0, 200);
    }
    let (status, wait, said) = changed(&server, path, &alice, switch(false));
    assert_eq!((status, said.as_str()), (409, generic));
    assert!(
        wait.is_some_and(|wait| wait > 86_340 && wait <= 86_400),
        "{wait:?}"
    );

    // the addresses that wait are a page, asked for after what the page before gave
    let root = login(&server, "root-of-here");
    let waiting = get(&server, "/web/users/unverified-emails?after=", &root.0);
    assert_eq!(waiting, (200, json!({"items":[],"next":null})));
    for refused in ["x", "1.2", "alice%40example.com"] {
        let path = format!("/web/users/unverified-emails?after={refused}");
        assert_eq!(get(&server, &path, &root.0).0, 409, "{refused}");
    }
    assert_eq!(
        get(&server, "/web/users/unverified-emails?before=1", &root.0).0,
        409
    );
}
