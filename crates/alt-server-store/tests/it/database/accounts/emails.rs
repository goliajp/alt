//! The addresses of an account: the three marks, whose word a verification is
//! on, and who is told an address that is not public.
use super::*;

/// address, verified, primary, public of each address of an account
fn addresses(f: &Fixture, account: &str) -> Vec<(String, bool, bool, bool)> {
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
            "account.created by local-operator",
            "email.added by local-operator",
            "email.verified by local-operator",
            "email.primary_changed by local-operator",
            "email.added by local-operator",
            "email.verified by local-operator",
            "email.public_changed by local-operator",
            "email.primary_changed by local-operator",
            "email.primary_changed by local-operator",
            "email.public_changed by local-operator",
            "email.public_changed by local-operator",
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
fn an_address_is_of_one_account_in_whatever_case_it_is_written() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let eve = made(&mut f, "eve");
    let store = &mut f.store;
    store
        .add_account_email(OPERATOR, "alice", "alice@example.com", true)
        .unwrap();
    store
        .add_account_email(OPERATOR, "alice", "pending@example.com", false)
        .unwrap();
    for taken in [
        "alice@example.com",
        "ALICE@EXAMPLE.COM",
        "Pending@example.com",
    ] {
        for verify in [false, true] {
            assert_eq!(
                refused(store.add_account_email(OPERATOR, "eve", taken, verify)),
                "address already belongs to an account"
            );
        }
        assert_eq!(
            refused(store.add_account_email(OPERATOR, "alice", taken, false)),
            "address already belongs to an account"
        );
    }
    // another account neither verifies it nor takes its marks
    assert_eq!(
        refused(store.verify_account_email(OPERATOR, "eve", "pending@example.com")),
        "no unverified address of this account"
    );
    assert_eq!(
        refused(store.set_primary_email(OPERATOR, "eve", "alice@example.com")),
        "no verified address of this account"
    );
    assert_eq!(
        refused(store.set_public_email(OPERATOR, "eve", Some("alice@example.com"))),
        "no verified address of this account"
    );
    assert_eq!(
        texts(
            &f,
            "SELECT count(*)::text FROM alt_account_emails WHERE account<>(SELECT account FROM alt_names WHERE name='alice')"
        ),
        ["0"]
    );

    // An address that was an account's and is gone from it is not another's
    // until that account released it: the history of whose it was is kept.
    let digest = texts(
        &f,
        "SELECT email_digest FROM alt_account_emails WHERE email='alice@example.com'",
    )
    .remove(0);
    let history = |f: &Fixture| {
        texts(
            f,
            "SELECT account||' '||event FROM alt_email_attribution_events ORDER BY sequence",
        )
    };
    assert_eq!(history(&f), [format!("{} began", alice.id)]);
    let gone = format!(
        "INSERT INTO alt_email_attribution_events(email_digest,account,event,occurred_at,recorded_at) VALUES('{digest}','{}','ended',2,2); UPDATE alt_account_emails SET is_primary=false WHERE email='alice@example.com'; DELETE FROM alt_account_emails WHERE email='alice@example.com'",
        alice.id
    );
    f.client().batch_execute(&gone).unwrap();
    assert_eq!(
        refused(
            f.store
                .add_account_email(OPERATOR, "eve", "alice@example.com", true)
        ),
        "address is held by the account it was removed from"
    );
    f.store
        .add_account_email(OPERATOR, "alice", "Alice@example.com", true)
        .unwrap();
    let gone = format!(
        "{gone}; INSERT INTO alt_email_attribution_events(email_digest,account,event,occurred_at,recorded_at) VALUES('{digest}','{}','released',3,3)",
        alice.id
    );
    f.client().batch_execute(&gone).unwrap();
    f.store
        .add_account_email(OPERATOR, "eve", "alice@example.com", true)
        .unwrap();
    assert_eq!(
        history(&f),
        [
            format!("{} began", alice.id),
            format!("{} ended", alice.id),
            format!("{} began", alice.id),
            format!("{} ended", alice.id),
            format!("{} released", alice.id),
            format!("{} began", eve.id),
        ]
    );
    // the facts name the address by a digest that is not the address
    assert_eq!(digest.len(), 64);
    let written = texts(
        &f,
        "SELECT details::text FROM alt_account_events UNION ALL SELECT details::text FROM alt_instance_audit UNION ALL SELECT email_digest FROM alt_email_attribution_events",
    );
    assert!(
        written.iter().all(|line| !line.contains("example.com")),
        "{written:?}"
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
                    e.attributes,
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
