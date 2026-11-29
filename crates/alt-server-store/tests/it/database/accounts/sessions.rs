//! What a session keeps of the sign-in, and when it is written down as used.
use super::*;

/// what signed in, and how long after the sign-in the session was last used and confirmed
fn kept(f: &Fixture, session: &alt_server_store::BrowserLogin) -> (Option<String>, i64, i64) {
    let digest =
        alt_server_store::Credential::identifier(&f.reopen().authenticate(&session.token).unwrap())
            .to_owned();
    let row = f.client().query_one(
        "SELECT device,last_used_at-created_at,confirmed_at-created_at FROM alt_web_sessions WHERE token_digest=$1",
        &[&digest],
    );
    let row = row.unwrap();
    (row.get(0), row.get(1), row.get(2))
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_session_keeps_what_signed_in_and_is_written_as_used_once_a_minute() {
    let mut f = Fixture::new();
    made(&mut f, "alice");
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let open = |f: &mut Fixture, agent: Option<&str>| {
        let address = "127.0.0.1".parse().unwrap();
        let proof = (f.store)
            .verify_browser_password(&origin(), "alice", PASSWORD, address)
            .unwrap()
            .unwrap();
        (f.store)
            .open_browser_session(&origin(), proof, 3_600_000, agent)
            .unwrap()
            .unwrap()
    };
    // what a browser says it is is kept as far as it can be shown, a line of it
    let said = format!("Mozilla/5.0 (X11)\t\u{0}\u{e9} {}", "a".repeat(300));
    let named = open(&mut f, Some(&said));
    let shown = format!("Mozilla/5.0 (X11) {}", "a".repeat(238));
    assert_eq!(shown.len(), 256);
    assert_eq!(kept(&f, &named), (Some(shown), 0, 0));
    for nothing in [None, Some(" \t "), Some("\u{e9}")] {
        let unnamed = open(&mut f, nothing);
        assert_eq!(kept(&f, &unnamed), (None, 0, 0));
    }

    // a request of a session used within the minute writes nothing
    let credential = f.store.authenticate(&named.token).unwrap();
    f.store.browser_session(&credential, &origin()).unwrap();
    assert_eq!(kept(&f, &named).1, 0);
    // one that finds it a minute old writes that it was used now
    let aged = "UPDATE alt_web_sessions SET last_used_at=created_at-60000 WHERE token_digest=$1";
    let age = |f: &Fixture| {
        (f.client().execute(aged, &[&credential.identifier()])).unwrap();
        assert_eq!(kept(f, &named).1, -60_000);
    };
    age(&f);
    // checking the credential alone is no use of the session
    f.store.authenticate(&named.token).unwrap();
    assert_eq!(kept(&f, &named).1, -60_000);
    f.store.browser_session(&credential, &origin()).unwrap();
    let (_, used, confirmed) = kept(&f, &named);
    assert!(used >= 0, "{used}");
    assert_eq!(confirmed, 0);

    // while another request has the session, this one leaves the writing to it
    age(&f);
    let mut other = f.client();
    other
        .batch_execute("BEGIN; SELECT 1 FROM alt_web_sessions FOR SHARE")
        .unwrap();
    f.store.browser_session(&credential, &origin()).unwrap();
    assert_eq!(kept(&f, &named).1, -60_000);
    other.batch_execute("COMMIT").unwrap();
    f.store.browser_session(&credential, &origin()).unwrap();
    assert!(kept(&f, &named).1 >= 0);

    // a session that is over is not written as used
    age(&f);
    let digest = credential.identifier().to_owned();
    f.store.browser_logout(&credential, &origin()).unwrap();
    assert!(f.store.browser_session(&credential, &origin()).is_err());
    let row = f.client().query_one(
        "SELECT last_used_at-created_at FROM alt_web_sessions WHERE token_digest=$1",
        &[&digest],
    );
    assert_eq!(row.unwrap().get::<_, i64>(0), -60_000);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_session_from_before_the_upgrade_was_last_used_and_confirmed_when_it_was_opened() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    of_actor(&mut f, "owner", PASSWORD);
    let session = signed_in(&mut f, "owner", PASSWORD).unwrap();
    schema_25::as_schema_24(&f);
    schema_25::migrated(&mut f, 24);
    // what the earlier schema did not keep of it: nothing of what signed in
    assert_eq!(kept(&f, &session), (None, 0, 0));
    let credential = f.store.authenticate(&session.token).unwrap();
    f.store.browser_session(&credential, &origin()).unwrap();
}
