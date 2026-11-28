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

/// account and whether verified, of every account that has `email`
fn holders(f: &Fixture, email: &str) -> Vec<(String, bool)> {
    let rows = f.client().query(
        "SELECT n.name,e.verified_at IS NOT NULL FROM alt_account_emails e JOIN alt_names n ON n.account=e.account WHERE e.email=$1 ORDER BY 1",
        &[&email],
    );
    (rows.unwrap().iter())
        .map(|row| (row.get(0), row.get(1)))
        .collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_address_nobody_verified_holds_nothing_and_a_verified_one_is_of_one_account() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let eve = made(&mut f, "eve");
    let carol = made(&mut f, "carol");
    let store = &mut f.store;
    // three accounts add one address, in whatever case, and none keeps another out
    for (account, written) in [
        ("alice", "shared@example.com"),
        ("eve", "Shared@Example.com"),
        ("carol", "SHARED@EXAMPLE.COM"),
    ] {
        store
            .add_account_email(OPERATOR, account, written, false)
            .unwrap();
    }
    assert_eq!(
        refused(store.add_account_email(OPERATOR, "eve", "shared@example.com", false)),
        "address is already on this account"
    );
    assert_eq!(
        holders(&f, "shared@example.com"),
        [
            ("alice".into(), false),
            ("carol".into(), false),
            ("eve".into(), false)
        ]
    );
    // whoever verifies it first has it, and what the others had of it goes
    f.store
        .verify_account_email(OPERATOR, "eve", "shared@example.com")
        .unwrap();
    assert_eq!(holders(&f, "shared@example.com"), [("eve".into(), true)]);
    for other in [&alice, &carol] {
        assert_eq!(
            events(&f, &other.id)[1..],
            ["email.added by operator", "email.removed by server"]
        );
    }
    assert_eq!(
        texts(
            &f,
            "SELECT DISTINCT details->>'why' FROM alt_account_events WHERE event='email.removed'"
        ),
        ["verified_elsewhere"]
    );
    // Another account still adds it, and is not told whose it is; it does not
    // verify it and takes none of its marks.
    let store = &mut f.store;
    store
        .add_account_email(OPERATOR, "alice", "shared@example.com", false)
        .unwrap();
    assert_eq!(
        refused(store.verify_account_email(OPERATOR, "alice", "shared@example.com")),
        "address is verified by another account"
    );
    assert_eq!(
        refused(store.add_account_email(OPERATOR, "carol", "shared@example.com", true)),
        "address is verified by another account"
    );
    assert_eq!(
        refused(store.verify_account_email(OPERATOR, "carol", "shared@example.com")),
        "no unverified address of this account"
    );
    assert_eq!(
        refused(store.set_primary_email(OPERATOR, "alice", "shared@example.com")),
        "no verified address of this account"
    );
    assert_eq!(
        refused(store.set_public_email(OPERATOR, "alice", Some("shared@example.com"))),
        "no verified address of this account"
    );
    assert_eq!(
        holders(&f, "shared@example.com"),
        [("alice".into(), false), ("eve".into(), true)]
    );

    // An address that was an account's and is gone from it is not verified by
    // another until that account released it: the history of whose it was is kept.
    f.store
        .add_account_email(OPERATOR, "alice", "alice@example.com", true)
        .unwrap();
    let digest = texts(
        &f,
        "SELECT email_digest FROM alt_account_emails WHERE email='alice@example.com'",
    )
    .remove(0);
    let history = |f: &Fixture| {
        texts(
            f,
            &format!(
                "SELECT account||' '||event FROM alt_email_attribution_events WHERE email_digest='{digest}' ORDER BY sequence"
            ),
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
        .add_account_email(OPERATOR, "eve", "alice@example.com", false)
        .unwrap();
    f.store
        .add_account_email(OPERATOR, "alice", "Alice@example.com", true)
        .unwrap();
    assert_eq!(holders(&f, "alice@example.com"), [("alice".into(), true)]);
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
fn an_address_nobody_verified_in_a_week_goes_and_a_fact_says_so() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let store = &mut f.store;
    for (address, verify) in [
        ("verified@example.com", true),
        ("late@example.com", false),
        ("fresh@example.com", false),
    ] {
        store
            .add_account_email(OPERATOR, "alice", address, verify)
            .unwrap();
    }
    let week = alt_server_store::UNVERIFIED_EMAIL_MS as i64;
    assert_eq!(week, 604_800_000);
    // the first two were added a week and a moment ago
    (f.client())
        .execute(
            "UPDATE alt_account_emails SET added_at=added_at-$1-60000 WHERE email<>'fresh@example.com'",
            &[&week],
        )
        .unwrap();
    let mut seen = Default::default();
    let removed =
        (f.store).remove_what_is_over(100, &mut seen, &mut |name, error| panic!("{name}: {error}"));
    assert_eq!(removed.unverified_emails, 1);
    assert_eq!(
        addresses(&f, &alice.id),
        [
            ("verified@example.com".into(), true, true, false),
            ("fresh@example.com".into(), false, false, false),
        ]
    );
    let last = texts(
        &f,
        "SELECT event||' '||actor_kind||' '||(actor IS NULL)||' '||(details->>'why')||' '||length(details->>'email') FROM alt_account_events ORDER BY sequence DESC LIMIT 1",
    );
    assert_eq!(last, ["email.removed server true unverified_too_long 64"]);
    let again =
        (f.store).remove_what_is_over(100, &mut seen, &mut |name, error| panic!("{name}: {error}"));
    assert_eq!(again.unverified_emails, 0);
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
