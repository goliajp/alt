//! An address nobody verified: what it keeps others from, which is nothing, and how long it stays.
use super::emails::addresses;
use super::*;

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
        "address is verified by another account"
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
        "INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) VALUES(1,'{digest}','{}','ended',2,2); UPDATE alt_account_emails SET is_primary=false WHERE email='alice@example.com'; DELETE FROM alt_account_emails WHERE email='alice@example.com'",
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
        "{gone}; INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) VALUES(1,'{digest}','{}','released',3,3)",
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
        "SELECT event||' '||actor_kind||' '||(actor IS NULL)||' '||(details->>'why')||' '||length(details->>'email')||' '||(details->>'key') FROM alt_account_events ORDER BY sequence DESC LIMIT 1",
    );
    assert_eq!(last, ["email.removed server true unverified_too_long 64 1"]);
    let again =
        (f.store).remove_what_is_over(100, &mut seen, &mut |name, error| panic!("{name}: {error}"));
    assert_eq!(again.unverified_emails, 0);
}
