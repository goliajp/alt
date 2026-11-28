//! What the account of a browser session does to itself: it reads what it is
//! and changes what it is called, and what whoever took over an open session
//! could not undo is done only a while after the session proved to be the account.
use super::*;
use alt_server_store::{Credential, Error};

/// a session of `login`, signed in just now from an address of its own
pub(super) fn session(f: &mut Fixture, login: &str) -> Credential {
    let opened = signed_in(f, login, PASSWORD).unwrap();
    f.store.authenticate(&opened.token).unwrap()
}
/// every session proved to be its account longer ago than counts
pub(super) fn aged(f: &Fixture) {
    (f.client())
        .batch_execute("UPDATE alt_web_sessions SET confirmed_at=confirmed_at-900000")
        .unwrap();
}
/// the session of `credential` proves to be its account, by `password`
pub(super) fn proved(f: &mut Fixture, credential: &Credential, password: &str) {
    let from = "198.51.100.77".parse().unwrap();
    let attempt = (f.store).admit_confirmation(credential, &origin(), from);
    let proof = attempt.unwrap().check(password).unwrap().unwrap();
    (f.store)
        .confirm_identity(credential, &origin(), &proof)
        .unwrap();
}
pub(super) fn unconfirmed<T>(done: alt_server_store::Result<T>) -> bool {
    matches!(done, Err(Error::Unconfirmed))
}
fn names(f: &Fixture, account: &str) -> Vec<String> {
    let rows = f.client().query(
        "SELECT name||' '||(retired_at IS NULL) FROM alt_names WHERE account=$1 ORDER BY name",
        &[&account],
    );
    rows.unwrap().iter().map(|row| row.get(0)).collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_reads_itself_and_is_shown_by_the_name_it_gives_itself() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    let own = session(&mut f, "alice");
    let told = f.store.own_account(&own, &origin()).unwrap();
    assert_eq!(
        (told.account.id.as_str(), told.account.login_name.as_str()),
        (alice.id.as_str(), "alice")
    );
    assert_eq!(told.confirmation, ["password"]);
    let opened = texts(
        &f,
        "SELECT (confirmed_at+900000)::text FROM alt_web_sessions",
    );
    assert_eq!(opened, [told.confirmed_until_unix_ms]);
    // a token is no session: what an account does to itself, it does signed in
    assert!(matches!(
        f.store.own_account(&f.credential.clone(), &origin()),
        Err(Error::Unauthorized)
    ));

    // the name it is shown by needs no proof; the fact holds no name
    aged(&f);
    let shown = (f.store).set_own_display_name(&own, &origin(), "Alice of Example");
    assert_eq!(shown.unwrap().display_name, "Alice of Example");
    (f.store)
        .set_own_display_name(&own, &origin(), "Alice of Example")
        .unwrap();
    assert_eq!(
        refused(f.store.set_own_display_name(&own, &origin(), " ")),
        "display name"
    );
    let changed = format!("profile.display_name_changed by {}", alice.id);
    let told: Vec<String> = events(&f, &alice.id);
    assert_eq!(told.iter().filter(|event| **event == changed).count(), 1);
    assert_eq!(
        texts(
            &f,
            "SELECT details::text FROM alt_account_events WHERE event='profile.display_name_changed'"
        ),
        ["{}"]
    );

    // an account that only reads changes nothing of itself, and still reads itself
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::ReadOnly)
        .unwrap();
    let reading = session(&mut f, "alice");
    assert_eq!(
        refused(f.store.set_own_display_name(&reading, &origin(), "Another")),
        "this account only reads: it changes nothing of itself"
    );
    assert_eq!(
        refused(f.store.set_own_login_name(&reading, &origin(), "another")),
        "this account only reads: it changes nothing of itself"
    );
    let told = f.store.own_account(&reading, &origin()).unwrap();
    assert_eq!(told.account.state, "read_only");
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_login_name_is_changed_after_a_proof_and_the_one_before_stays_with_the_account() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    made(&mut f, "bob");
    let human = Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    };
    (f.store)
        .issue_local_token(&f.credential, "ci", &human, future(), false)
        .unwrap();
    let (own, other) = (session(&mut f, "alice"), session(&mut f, "bob"));
    aged(&f);
    assert!(unconfirmed(f.store.set_own_login_name(
        &own,
        &origin(),
        "alice-b"
    )));
    assert_eq!(names(&f, &alice.id), ["alice true"]);
    proved(&mut f, &own, PASSWORD);
    proved(&mut f, &other, PASSWORD);

    let renamed = f.store.set_own_login_name(&own, &origin(), "alice-b");
    assert_eq!(renamed.unwrap().login_name, "alice-b");
    assert_eq!(names(&f, &alice.id), ["alice false", "alice-b true"]);
    // she signs in by the name she has now; the one before leads nowhere for a sign-in
    assert!(signed_in(&mut f, "alice", PASSWORD).is_none());
    assert!(signed_in(&mut f, "alice-b", PASSWORD).is_some());
    // and is given to nobody else: not to a new account, not to another that renames itself
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &person("alice"))),
        "login name is taken"
    );
    for (name, why) in [
        ("alice", "login name is taken"),
        ("alice-b", "login name is taken"),
        ("admin", "login name is reserved"),
        (
            "ci",
            "login name is what another actor goes by: its tokens and grants are not this account's",
        ),
    ] {
        assert_eq!(
            refused(f.store.set_own_login_name(&other, &origin(), name)),
            why
        );
    }
    let form = refused(f.store.set_own_login_name(&other, &origin(), "Bad_Name"));
    assert!(form.starts_with("login name: "), "{form}");

    // the name she has is no change; the name she had is hers to take back
    let facts = |f: &Fixture| {
        texts(
            f,
            "SELECT (details->>'taken_back') FROM alt_account_events WHERE event='name.changed' ORDER BY sequence",
        )
    };
    (f.store)
        .set_own_login_name(&own, &origin(), "alice-b")
        .unwrap();
    assert_eq!(facts(&f), ["false"]);
    let back = f.store.set_own_login_name(&own, &origin(), "alice");
    assert_eq!(back.unwrap().login_name, "alice");
    assert_eq!(names(&f, &alice.id), ["alice true", "alice-b false"]);
    assert_eq!(facts(&f), ["false", "true"]);
    // no fact and no audit entry holds a name
    assert_eq!(
        texts(
            &f,
            "SELECT count(*)::text FROM (SELECT details::text AS told FROM alt_account_events UNION ALL SELECT details::text FROM alt_instance_audit WHERE action='account.login_name') told WHERE told LIKE '%alice%'"
        ),
        ["0"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_session_proves_to_be_its_account_by_its_password_and_the_attempts_count_with_the_sign_ins() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    made(&mut f, "alice");
    let own = session(&mut f, "alice");
    aged(&f);
    let attempt = |f: &mut Fixture, password: &str, from: &str| {
        let admitted = (f.store).admit_confirmation(&own, &origin(), from.parse().unwrap());
        admitted.map(|attempt| attempt.check(password).unwrap())
    };
    // ten a minute from one address, and a sign-in as her from there is one of them
    for _ in 0..10 {
        assert!(
            attempt(&mut f, "not her password", "192.0.2.7")
                .unwrap()
                .is_none()
        );
    }
    assert!(matches!(
        attempt(&mut f, PASSWORD, "192.0.2.7"),
        Err(Error::Attempts(_))
    ));
    let signing_in = (f.store).admit_browser_password(
        &origin(),
        "alice",
        PASSWORD,
        "192.0.2.7".parse().unwrap(),
    );
    assert!(matches!(signing_in, Err(Error::Attempts(_))));
    assert!(unconfirmed(f.store.set_own_login_name(
        &own,
        &origin(),
        "alice-b"
    )));

    // a proof of a password that is hers no more proves nothing
    let stale = attempt(&mut f, PASSWORD, "192.0.2.8").unwrap().unwrap();
    (f.client())
        .batch_execute("UPDATE alt_account_passwords SET set_at=set_at+1, hash=hash||'0'")
        .unwrap();
    assert!(matches!(
        f.store.confirm_identity(&own, &origin(), &stale),
        Err(Error::Unauthorized)
    ));
    (f.client())
        .batch_execute("UPDATE alt_account_passwords SET hash=left(hash,length(hash)-1)")
        .unwrap();

    let proof = attempt(&mut f, PASSWORD, "192.0.2.8").unwrap().unwrap();
    let until = f.store.confirm_identity(&own, &origin(), &proof).unwrap();
    let told = f.store.own_account(&own, &origin()).unwrap();
    assert_eq!(told.confirmed_until_unix_ms, until);
    (f.store)
        .set_own_login_name(&own, &origin(), "alice-b")
        .unwrap();
    assert_eq!(
        texts(
            &f,
            "SELECT count(*)::text FROM alt_instance_audit WHERE action='session.confirm'"
        ),
        ["1"]
    );
}
