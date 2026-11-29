//! What is asked for and is so already changes nothing and is no fact; and
//! what a change of the kind of an account ends.
use super::states::token;
use super::*;

/// how many facts and audit records there are, and the generation of the account
fn written(f: &Fixture, account: &str) -> (i64, i64, i64) {
    let row = f.client().query_one(
        "SELECT (SELECT count(*) FROM alt_account_events),(SELECT count(*) FROM alt_instance_audit),generation FROM alt_accounts WHERE id=$1",
        &[&account],
    );
    let row = row.unwrap();
    (row.get(0), row.get(1), row.get(2))
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn what_an_account_is_already_it_is_not_made_again() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let store = &mut f.store;
    for address in ["first@example.com", "second@example.com"] {
        store
            .add_account_email(OPERATOR, "alice", address, true)
            .unwrap();
    }
    let before = written(&f, &alice.id);
    let store = &mut f.store;
    store
        .set_primary_email(OPERATOR, "alice", "First@example.com")
        .unwrap();
    store.set_public_email(OPERATOR, "alice", None).unwrap();
    store
        .set_account_state(OPERATOR, "alice", AccountState::Active)
        .unwrap();
    store
        .set_account_kind(OPERATOR, "alice", AccountKind::Human, None)
        .unwrap();
    assert_eq!(written(&f, &alice.id), before);
    // a change is a fact and an audit record, and the same again is none
    let shown = |f: &mut Fixture| {
        (f.store)
            .set_public_email(OPERATOR, "alice", Some("second@example.com"))
            .unwrap()
            .public_email
    };
    assert_eq!(shown(&mut f).as_deref(), Some("second@example.com"));
    let changed = written(&f, &alice.id);
    assert_eq!(changed, (before.0 + 1, before.1 + 1, before.2));
    assert_eq!(shown(&mut f).as_deref(), Some("second@example.com"));
    assert_eq!(written(&f, &alice.id), changed);
    // the facts that say the primary address changed each name the one before
    assert_eq!(
        texts(
            &f,
            "SELECT (details->>'previous' IS NULL)::text FROM alt_account_events WHERE event='email.primary_changed' ORDER BY sequence"
        ),
        ["true"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_change_of_the_kind_of_an_account_ends_its_sessions_and_its_tokens() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let session = signed_in(&mut f, "alice", PASSWORD).unwrap();
    let (issued, credential) = token(&mut f, "alice", false);
    let kind = f.store.principal(&credential).unwrap().attribution.kind;
    assert_eq!(kind, ActorKind::Human);
    let service = (f.store)
        .set_account_kind(OPERATOR, "alice", AccountKind::Service, None)
        .unwrap();
    assert_eq!((service.kind.as_str(), service.generation), ("service", 2));
    // what said it was a person is over; it signs in again, as what it is now
    assert!(f.store.authenticate(&session.token).is_err());
    assert!(f.store.authenticate(&issued).is_err());
    assert_eq!(
        texts(
            &f,
            "SELECT DISTINCT revoked::text FROM alt_credentials WHERE actor_id<>'owner'"
        ),
        ["true"]
    );
    let again = signed_in(&mut f, "alice", PASSWORD).unwrap();
    let credential = f.store.authenticate(&again.token).unwrap();
    assert_eq!(
        f.store.principal(&credential).unwrap().attribution.kind,
        ActorKind::Service
    );
    assert_eq!(
        events(&f, &alice.id),
        [
            "account.created by operator",
            "account.kind_changed by operator"
        ]
    );
}
