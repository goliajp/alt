//! The addresses an account changes itself, and what an administrator is shown
//! of accounts and of the addresses that wait to be verified.
use super::own::{aged, proved, session, unconfirmed};
use super::*;
use alt_server_store::Error;

/// the facts of an address `email` of key 1, as the tests digest: its events in order
fn attributed(f: &Fixture, email: &str) -> Vec<String> {
    let key = [7u8; 32];
    let digest = (alt_hash::blake3::keyed_hash(&key, email.as_bytes()).to_hex()).to_string();
    let rows = f.client().query(
        "SELECT event FROM alt_email_attribution_events WHERE email_digest=$1 ORDER BY sequence",
        &[&digest],
    );
    rows.unwrap().iter().map(|row| row.get(0)).collect()
}
fn marks(shown: &[alt_server_store::AccountEmail]) -> Vec<String> {
    (shown.iter())
        .map(|email| {
            format!(
                "{} verified:{} primary:{} public:{} attributes:{}",
                email.email,
                email.verified_at_unix_ms.is_some(),
                email.primary,
                email.public,
                email.attributes_commits
            )
        })
        .collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_adds_marks_and_removes_its_addresses_itself_after_a_proof() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    made(&mut f, "alice");
    made(&mut f, "eve");
    let own = session(&mut f, "alice");
    aged(&f);
    let o = origin();
    assert!(unconfirmed(f.store.add_own_email(
        &own,
        &o,
        "a@example.com"
    )));
    assert!(unconfirmed(f.store.remove_own_email(
        &own,
        &o,
        "a@example.com",
        false
    )));
    assert!(unconfirmed(f.store.set_own_primary_email(
        &own,
        &o,
        "a@example.com"
    )));
    assert!(unconfirmed(f.store.set_own_public_email(&own, &o, None)));
    assert!(unconfirmed(f.store.set_own_email_attributes_commits(
        &own,
        &o,
        "a@example.com",
        false
    )));
    // what it has is read without a proof
    assert_eq!(marks(&f.store.own_emails(&own, &o).unwrap()), [""; 0]);
    proved(&mut f, &own, PASSWORD);

    // an address it adds is not verified, and is none to mark until it is
    (f.store).add_own_email(&own, &o, "A@Example.com").unwrap();
    assert_eq!(
        refused(f.store.add_own_email(&own, &o, "a@example.com")),
        "address is already on this account"
    );
    assert_eq!(
        refused(f.store.set_own_primary_email(&own, &o, "a@example.com")),
        "no verified address of this account"
    );
    for address in ["a@example.com", "b@example.com", "c@example.com"] {
        if address != "a@example.com" {
            f.store.add_own_email(&own, &o, address).unwrap();
        }
        (f.store)
            .verify_account_email(OPERATOR, "alice", address)
            .unwrap();
    }
    f.store.add_own_email(&own, &o, "d@example.com").unwrap();
    let shown = (f.store).set_own_public_email(&own, &o, Some("b@example.com"));
    assert_eq!(
        shown.unwrap().public_email.as_deref(),
        Some("b@example.com")
    );
    f.store
        .set_own_primary_email(&own, &o, "b@example.com")
        .unwrap();
    assert_eq!(
        marks(&f.store.own_emails(&own, &o).unwrap()),
        [
            "a@example.com verified:true primary:false public:false attributes:true",
            "b@example.com verified:true primary:true public:true attributes:true",
            "c@example.com verified:true primary:false public:false attributes:true",
            "d@example.com verified:false primary:false public:false attributes:true",
        ]
    );

    // whether a commit by an address counts is switched, and the facts say from when until when
    for attributes in [false, false, true] {
        (f.store)
            .set_own_email_attributes_commits(&own, &o, "c@example.com", attributes)
            .unwrap();
    }
    assert_eq!(attributed(&f, "c@example.com"), ["began", "ended", "began"]);
    (f.store)
        .set_own_email_attributes_commits(&own, &o, "c@example.com", false)
        .unwrap();

    // The primary address stays. Another goes, and is kept from everyone else
    // unless she lets it go; one nobody verified leaves nothing behind.
    assert_eq!(
        refused(f.store.remove_own_email(&own, &o, "b@example.com", true)),
        "the primary address stays: make another address the primary one first"
    );
    f.store
        .remove_own_email(&own, &o, "a@example.com", false)
        .unwrap();
    f.store
        .remove_own_email(&own, &o, "c@example.com", true)
        .unwrap();
    f.store
        .remove_own_email(&own, &o, "d@example.com", true)
        .unwrap();
    assert_eq!(attributed(&f, "a@example.com"), ["began", "ended"]);
    assert_eq!(
        attributed(&f, "c@example.com"),
        ["began", "ended", "began", "ended", "released"]
    );
    assert_eq!(attributed(&f, "d@example.com"), [""; 0]);
    assert_eq!(
        refused(f.store.remove_own_email(&own, &o, "a@example.com", false)),
        "no such address of this account"
    );
    assert_eq!(
        refused(
            f.store
                .add_account_email(OPERATOR, "eve", "a@example.com", true)
        ),
        "address is held by the account it was removed from"
    );
    (f.store)
        .add_account_email(OPERATOR, "eve", "c@example.com", true)
        .unwrap();
    // an address of another account is none of hers
    assert_eq!(
        refused(f.store.remove_own_email(&own, &o, "c@example.com", true)),
        "no such address of this account"
    );
    assert_eq!(
        marks(&f.store.own_emails(&own, &o).unwrap()),
        ["b@example.com verified:true primary:true public:true attributes:true"]
    );
    // no fact and no audit entry has an address
    assert_eq!(
        texts(
            &f,
            "SELECT count(*)::text FROM (SELECT details::text AS told FROM alt_account_events UNION ALL SELECT details::text FROM alt_instance_audit) told WHERE told LIKE '%example.com%'"
        ),
        ["0"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_administrator_is_shown_the_primary_addresses_and_verifies_what_waits_and_nobody_else_is() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    let root = NewAccount {
        administrator: true,
        ..person("root-of-here")
    };
    let root = f.store.create_account(OPERATOR, &root).unwrap();
    (f.store)
        .add_account_email(OPERATOR, "alice", "private@example.com", true)
        .unwrap();
    let (own, administrator) = (session(&mut f, "alice"), session(&mut f, "root-of-here"));
    let o = origin();
    f.store
        .add_own_email(&own, &o, "waiting@example.com")
        .unwrap();

    let by = Authority::Administrator(&administrator);
    let (accounts, next) = f.store.administered_accounts(by, "", 100).unwrap();
    let shown: Vec<(&str, Option<&str>)> = (accounts.iter())
        .map(|account| {
            (
                account.login_name.as_str(),
                account.primary_email.as_deref(),
            )
        })
        .collect();
    assert!(next.is_none() && shown.contains(&("alice", Some("private@example.com"))));
    assert!(shown.contains(&("root-of-here", None)));
    let waiting = f.store.unverified_emails(by, "", 100).unwrap().0;
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        (
            waiting[0].account.as_str(),
            waiting[0].login_name.as_str(),
            waiting[0].email.as_str()
        ),
        (alice.id.as_str(), "alice", "waiting@example.com")
    );
    // nobody who is no administrator is shown either, and a page is a hundred at most
    let other = Authority::Administrator(&own);
    assert!(matches!(
        f.store.administered_accounts(other, "", 100),
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        f.store.unverified_emails(other, "", 100),
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        f.store
            .verify_account_email(other, &alice.id, "waiting@example.com"),
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        f.store.administered_accounts(by, "", 101),
        Err(Error::Limit(_))
    ));
    let (first, next) = f.store.administered_accounts(by, "", 1).unwrap();
    assert_eq!(
        (first.len(), next.as_deref()),
        (1, Some(first[0].id.as_str()))
    );

    // the administrator says the address is verified, and the fact says who did
    (f.store)
        .verify_account_email(by, &alice.id, "waiting@example.com")
        .unwrap();
    assert_eq!(f.store.unverified_emails(by, "", 100).unwrap().0.len(), 0);
    assert_eq!(
        texts(
            &f,
            "SELECT actor_kind||' '||actor||' '||(details->>'by') FROM alt_account_events WHERE event='email.verified' ORDER BY sequence DESC LIMIT 1"
        ),
        [format!("account {} administrator", root.id)]
    );
}
