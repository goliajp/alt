//! Signing in: by the login name or by any verified address of the account, in
//! whatever case; and one answer for an account that is not there, a password
//! that is wrong and an account that is disabled.
use super::*;

/// alice, with a primary address, another verified one and one that is not
fn alice(f: &mut Fixture) -> Account {
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(f, "alice");
    let store = &mut f.store;
    store
        .add_account_email(OPERATOR, "alice", "primary@example.com", true)
        .unwrap();
    store
        .add_account_email(OPERATOR, "alice", "other@example.com", true)
        .unwrap();
    store
        .add_account_email(OPERATOR, "alice", "unverified@example.com", false)
        .unwrap();
    alice
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_login_name_and_every_verified_address_sign_in_in_whatever_case() {
    let mut f = Fixture::new();
    let alice = alice(&mut f);
    for typed in [
        "alice",
        "ALICE",
        "Alice",
        "primary@example.com",
        "Primary@Example.COM",
        "other@example.com",
        "OTHER@EXAMPLE.COM",
    ] {
        let session = signed_in(&mut f, typed, PASSWORD).unwrap_or_else(|| panic!("{typed}"));
        assert_eq!(session.user.id, alice.id, "{typed}");
        assert_eq!(session.user.login_name, "alice");
        let credential = f.store.authenticate(&session.token).unwrap();
        assert_eq!(
            f.store.principal(&credential).unwrap().actor_id,
            alice.actor_id
        );
        f.store.browser_logout(&credential, &origin()).unwrap();
    }
    // an address nobody verified signs nobody in, nor does what is no name and
    // no address of the account
    for typed in [
        "unverified@example.com",
        "alice@example.com",
        "primary",
        &alice.id,
        "alice ",
        " alice",
        "do\tra",
    ] {
        let refused = (f.store).browser_login(
            &origin(),
            typed,
            PASSWORD,
            "127.0.0.1".parse().unwrap(),
            3_600_000,
        );
        assert!(!matches!(refused, Ok(Some(_))), "{typed}");
    }
    f.store
        .verify_account_email(OPERATOR, "alice", "unverified@example.com")
        .unwrap();
    assert!(signed_in(&mut f, "Unverified@example.com", PASSWORD).is_some());
    // the name an account gave up signs nobody in
    (f.client()).batch_execute("UPDATE alt_names SET retired_at=1 WHERE name='alice'; INSERT INTO alt_names(name,account,claimed_at) SELECT 'example-user',account,2 FROM alt_names WHERE name='alice'").unwrap();
    assert!(signed_in(&mut f, "alice", PASSWORD).is_none());
    assert!(signed_in(&mut f, "example-user", PASSWORD).is_some());
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn no_account_a_wrong_password_and_a_disabled_account_get_one_answer() {
    let mut f = Fixture::new();
    alice(&mut f);
    made(&mut f, "disabled");
    f.store
        .add_account_email(OPERATOR, "disabled", "disabled@example.com", true)
        .unwrap();
    f.store
        .set_account_state(OPERATOR, "disabled", AccountState::Disabled)
        .unwrap();
    let service = NewAccount {
        kind: AccountKind::Service,
        password: None,
        ..person("service")
    };
    f.store.create_account(OPERATOR, &service).unwrap();
    let address: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let mut spent = Vec::new();
    for (typed, password) in [
        ("nobody", PASSWORD),
        ("nobody@example.com", PASSWORD),
        ("alice", "not the password of the account"),
        ("primary@example.com", "not the password of the account"),
        ("disabled", PASSWORD),
        ("disabled@example.com", PASSWORD),
        ("service", PASSWORD),
        ("alice", PASSWORD),
    ] {
        // admitted alike, counted alike, and each with one check of a password
        let attempt = (f.store)
            .admit_browser_password(&origin(), typed, password, address)
            .unwrap();
        let began = std::time::Instant::now();
        let proof = attempt.check(password).unwrap();
        spent.push((typed, password == PASSWORD, began.elapsed()));
        assert_eq!(
            proof.is_some(),
            typed == "alice" && password == PASSWORD,
            "{typed}"
        );
    }
    let sessions: i64 = (f
        .client()
        .query_one("SELECT count(*) FROM alt_web_sessions", &[]))
    .unwrap()
    .get(0);
    assert_eq!(sessions, 0);
    // Each attempt is counted for what was typed, and once more: the three
    // for alice for her account, and the others for what was typed again.
    let counted = |kind: &str| {
        let counted = format!(
            "SELECT attempts::text FROM alt_login_budgets WHERE key LIKE '{kind}-at:%' ORDER BY 1"
        );
        texts(&f, &counted)
    };
    assert_eq!(counted("login"), ["1", "1", "1", "1", "1", "1", "2"]);
    assert_eq!(counted("account"), ["1", "1", "1", "1", "1", "3"]);
    println!("password checks: {spent:?}");
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_session_is_not_opened_for_an_account_that_changed_after_its_password_matched() {
    let mut f = Fixture::new();
    alice(&mut f);
    let address: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let proof = |f: &mut Fixture| {
        (f.store
            .verify_browser_password(&origin(), "alice", PASSWORD, address)
            .unwrap())
        .unwrap()
    };
    let matched = proof(&mut f);
    f.store
        .set_account_state(OPERATOR, "alice", AccountState::ReadOnly)
        .unwrap();
    assert!(
        f.store
            .open_browser_session(&origin(), matched, 60_000, None)
            .unwrap()
            .is_none()
    );
    let matched = proof(&mut f);
    (f.client())
        .batch_execute("DELETE FROM alt_account_passwords")
        .unwrap();
    assert!(
        f.store
            .open_browser_session(&origin(), matched, 60_000, None)
            .unwrap()
            .is_none()
    );
    assert!(signed_in(&mut f, "alice", PASSWORD).is_none());
    // a service that signs in is a service in what it then does
    let service = NewAccount {
        kind: AccountKind::Service,
        ..person("service")
    };
    f.store.create_account(OPERATOR, &service).unwrap();
    let session = signed_in(&mut f, "service", PASSWORD).unwrap();
    let credential = f.store.authenticate(&session.token).unwrap();
    assert_eq!(
        f.store.principal(&credential).unwrap().attribution.kind,
        ActorKind::Service
    );
}
