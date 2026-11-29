//! The addresses of an account: the three marks, whose word a verification is
//! on, and who is told an address that is not public.
use super::*;

/// address, verified, primary, public of each address of an account
pub(super) fn addresses(f: &Fixture, account: &str) -> Vec<(String, bool, bool, bool)> {
    let rows = f.client().query(
        "SELECT email,verified_at IS NOT NULL,is_primary,is_public FROM alt_account_emails WHERE account=$1 ORDER BY added_at,email",
        &[&account],
    );
    (rows.unwrap().iter())
        .map(|row| (row.get(0), row.get(1), row.get(2), row.get(3)))
        .collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_first_verified_address_is_the_primary_one_and_the_marks_move_between_verified_ones() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let store = &mut f.store;
    store
        .add_account_email(OPERATOR, "alice", "Private@Example.com", false)
        .unwrap();
    assert_eq!(
        addresses(&f, &alice.id),
        [("private@example.com".into(), false, false, false)]
    );
    let store = &mut f.store;
    // an address nobody verified is neither primary nor public
    assert_eq!(
        refused(store.set_primary_email(OPERATOR, "alice", "private@example.com")),
        "no verified address of this account"
    );
    assert_eq!(
        refused(store.set_public_email(OPERATOR, "alice", Some("private@example.com"))),
        "no verified address of this account"
    );
    store
        .verify_account_email(OPERATOR, "alice", "PRIVATE@example.com")
        .unwrap();
    assert_eq!(
        refused(store.verify_account_email(OPERATOR, "alice", "private@example.com")),
        "no unverified address of this account"
    );
    assert_eq!(
        refused(store.verify_account_email(OPERATOR, "alice", "absent@example.com")),
        "no unverified address of this account"
    );
    let shown = store
        .add_account_email(OPERATOR, &alice.id, "public@example.com", true)
        .unwrap();
    assert_eq!(shown.public_email, None);
    assert_eq!(
        addresses(&f, &alice.id),
        [
            ("private@example.com".into(), true, true, false),
            ("public@example.com".into(), true, false, false),
        ]
    );
    let store = &mut f.store;
    let shown = store
        .set_public_email(OPERATOR, "alice", Some("Public@example.com"))
        .unwrap();
    assert_eq!(shown.public_email.as_deref(), Some("public@example.com"));
    store
        .set_primary_email(OPERATOR, "alice", "public@example.com")
        .unwrap();
    assert_eq!(
        addresses(&f, &alice.id),
        [
            ("private@example.com".into(), true, false, false),
            ("public@example.com".into(), true, true, true),
        ]
    );
    let store = &mut f.store;
    store
        .set_primary_email(OPERATOR, "alice", "private@example.com")
        .unwrap();
    store
        .set_public_email(OPERATOR, "alice", Some("private@example.com"))
        .unwrap();
    let hidden = store.set_public_email(OPERATOR, "alice", None).unwrap();
    assert_eq!(hidden.public_email, None);
    assert_eq!(
        refused(store.set_primary_email(OPERATOR, "alice", "other@example.com")),
        "no verified address of this account"
    );
    assert_eq!(
        refused(store.add_account_email(OPERATOR, "alice", "not an address", false)),
        alt_server_store::EMAIL_RULE
    );
    // an address is written one way: what is not ASCII is refused, not folded
    for other in ["\u{c9}lise@example.com", "alice@b\u{fc}cher.example"] {
        assert_eq!(
            refused(store.add_account_email(OPERATOR, "alice", other, false)),
            alt_server_store::EMAIL_RULE
        );
    }
    assert_eq!(
        addresses(&f, &alice.id),
        [
            ("private@example.com".into(), true, true, false),
            ("public@example.com".into(), true, false, false),
        ]
    );
    assert_eq!(
        events(&f, &alice.id),
        [
            "account.created by operator",
            "email.added by operator",
            "email.verified by operator",
            "email.primary_changed by operator",
            "email.added by operator",
            "email.verified by operator",
            "email.public_changed by operator",
            "email.primary_changed by operator",
            "email.primary_changed by operator",
            "email.public_changed by operator",
            "email.public_changed by operator",
        ]
    );
    // the fact of a verification says whose word it was on
    assert_eq!(
        texts(
            &f,
            "SELECT DISTINCT details->>'by' FROM alt_account_events WHERE event='email.verified'"
        ),
        ["operator"]
    );
    f.store
        .add_account_email(
            Authority::Administrator(&f.credential),
            "alice",
            "third@example.com",
            true,
        )
        .unwrap();
    assert_eq!(
        texts(
            &f,
            "SELECT details->>'by' FROM alt_account_events WHERE event='email.verified' ORDER BY sequence DESC LIMIT 1"
        ),
        ["administrator"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_address_that_is_not_public_is_told_only_where_it_is_asked_for_by_an_administrator() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let store = &mut f.store;
    store
        .add_account_email(OPERATOR, "alice", "private@example.com", true)
        .unwrap();
    store
        .add_account_email(OPERATOR, "alice", "public@example.com", true)
        .unwrap();
    store
        .add_account_email(OPERATOR, "alice", "unverified@example.com", false)
        .unwrap();
    let account = store
        .set_public_email(OPERATOR, "alice", Some("public@example.com"))
        .unwrap();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let session = signed_in(&mut f, "alice", PASSWORD).unwrap();
    let credential = f.store.authenticate(&session.token).unwrap();
    let by = Authority::Administrator(&f.credential);
    let told = [
        alt_json::to_string(&account).unwrap(),
        alt_json::to_string(&f.store.accounts(OPERATOR, "", 10).unwrap()).unwrap(),
        alt_json::to_string(&f.store.accounts(by, "", 10).unwrap()).unwrap(),
        alt_json::to_string(&f.store.account(OPERATOR, "alice", false).unwrap()).unwrap(),
        alt_json::to_string(&f.store.account(by, "alice", false).unwrap()).unwrap(),
        alt_json::to_string(&f.store.local_users(&f.credential, "", 10).unwrap()).unwrap(),
        alt_json::to_string(&session.user).unwrap(),
        alt_json::to_string(&f.store.browser_session(&credential, &origin()).unwrap()).unwrap(),
        alt_json::to_string(&f.store.instance_audit(&f.credential, None, 100).unwrap()).unwrap(),
    ];
    for (at, told) in told.iter().enumerate() {
        assert!(
            !told.contains("private@") && !told.contains("unverified@"),
            "{at}: {told}"
        );
    }
    assert!(
        told[0].contains("\"public_email\":\"public@example.com\"")
            && told[3].contains("public@example.com")
    );
    assert!(!told[3].contains("\"emails\""));
    for by in [OPERATOR, by] {
        let detail = f.store.account(by, "alice", true).unwrap();
        let emails = detail.emails.unwrap();
        let flags: Vec<_> = (emails.iter())
            .map(|e| {
                (
                    e.email.as_str(),
                    e.verified_at_unix_ms.is_some(),
                    e.primary,
                    e.public,
                    e.attributes_commits,
                )
            })
            .collect();
        assert_eq!(
            flags,
            [
                ("private@example.com", true, true, false, true),
                ("public@example.com", true, false, true, true),
                ("unverified@example.com", false, false, false, true),
            ]
        );
    }
    // the account itself, which is no administrator, is told none of them here
    let own = Authority::Administrator(&credential);
    assert!(matches!(
        f.store.account(own, &alice.id, true),
        Err(alt_server_store::Error::Unauthorized)
    ));
}

/// The addresses of an account are counted by a transaction that reads what
/// is committed as it goes. A store says so itself for every change of them:
/// what the database or its role would have a transaction do is not asked.
#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_addresses_of_an_account_are_changed_whatever_the_database_would_have_a_transaction_be() {
    let f = Fixture::new();
    let mut client = f.client();
    client
        .batch_execute("SET default_transaction_isolation='repeatable read'")
        .unwrap();
    let mut store = Store::open(
        client,
        ByteStore::open(&f.root.path().join("bytes")).unwrap(),
        f.spec.clone(),
        SigningKey::from_bytes(&f.signing_seed),
        limits(),
    )
    .unwrap();
    store.email_keys(Some(crate::database::email_keys()));
    store.create_account(OPERATOR, &person("alice")).unwrap();
    for address in ["a@example.com", "b@example.com"] {
        (store.add_account_email(OPERATOR, "alice", address, true)).unwrap();
    }
    let alice = store.set_primary_email(OPERATOR, "alice", "b@example.com");
    assert_eq!(alice.unwrap().login_name, "alice");
    (store.set_account_state(OPERATOR, "alice", AccountState::ReadOnly)).unwrap();
    (store.reset_local_password(&f.credential, "alice", "another password of alice")).unwrap();
    assert_eq!(
        texts(&f, "SELECT email FROM alt_account_emails WHERE is_primary"),
        ["b@example.com"]
    );
}
