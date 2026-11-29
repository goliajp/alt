//! Whether an account may act: active, reading only, or disabled.
use super::*;

pub(super) fn token(f: &mut Fixture, actor: &str, administrator: bool) -> (String, Credential) {
    let human = Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    };
    let token = (f.store)
        .issue_local_token(&f.credential, actor, &human, future(), administrator)
        .unwrap();
    let credential = f.store.authenticate(&token).unwrap();
    (token, credential)
}
/// whether a publication of `actor` to the repository is begun for `credential`
pub(super) fn begins(f: &mut Fixture, credential: &Credential, actor: &str, request: &str) -> bool {
    let mut payload = Payload::new(request, None);
    payload.publication.key.actor_id = actor.into();
    (f.store)
        .begin(
            credential,
            &payload.publication,
            &payload.manifest,
            3_600_000,
        )
        .is_ok()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_that_only_reads_keeps_what_it_may_read_and_changes_nothing() {
    let mut f = Fixture::new();
    // another administrator that can act: the one below may then stop being one
    let other = NewAccount {
        administrator: true,
        ..person("other")
    };
    f.store.create_account(OPERATOR, &other).unwrap();
    let alice = NewAccount {
        administrator: true,
        ..person("alice")
    };
    let alice = f.store.create_account(OPERATOR, &alice).unwrap();
    (f.store
        .set_grants(&f.credential, "repository", "alice", true, true, &grants()))
    .unwrap();
    let (_, credential) = token(&mut f, "alice", true);
    assert!(begins(&mut f, &credential, &alice.id, "while-active"));
    assert!(f.store.instance_status(&credential).is_ok());

    let reading = f
        .store
        .set_account_state(OPERATOR, "alice", AccountState::ReadOnly)
        .unwrap();
    assert_eq!(
        (reading.state.as_str(), reading.generation),
        ("read_only", 2)
    );
    assert!(f.store.repository_info(&credential, "repository").is_ok());
    assert!(!begins(&mut f, &credential, &alice.id, "while-reading"));
    assert!(f.store.instance_status(&credential).is_err());
    assert!(
        f.store
            .create_repository(&credential, "another", 1000)
            .is_err()
    );
    // it still signs in, and what it signed in with before is over
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    assert!(signed_in(&mut f, "alice", PASSWORD).is_some());

    let active = f
        .store
        .set_account_state(OPERATOR, &alice.id, AccountState::Active)
        .unwrap();
    assert_eq!((active.state.as_str(), active.generation), ("active", 3));
    assert!(begins(&mut f, &credential, &alice.id, "active-again"));
    assert!(f.store.instance_status(&credential).is_ok());
    assert_eq!(
        events(&f, &alice.id),
        [
            "account.created by operator",
            "account.state_changed by operator",
            "account.state_changed by operator",
        ]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_disabled_account_has_no_token_and_no_session_left_and_gets_none() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let (issued, _) = token(&mut f, &alice.id, false);
    let session = signed_in(&mut f, "alice", PASSWORD).unwrap();
    let by = Authority::Administrator(&f.credential);
    f.store
        .set_account_state(by, "alice", AccountState::Disabled)
        .unwrap();
    assert!(f.store.authenticate(&issued).is_err());
    assert!(f.store.authenticate(&session.token).is_err());
    assert!(signed_in(&mut f, "alice", PASSWORD).is_none());
    // a token issued to it while it is disabled is of no use either
    let human = Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    };
    let later = (f
        .store
        .issue_local_token(&f.credential, "alice", &human, future(), false))
    .unwrap();
    assert!(f.store.authenticate(&later).is_err());
    f.store
        .set_account_state(OPERATOR, "alice", AccountState::Active)
        .unwrap();
    assert!(f.store.authenticate(&issued).is_err() && f.store.authenticate(&later).is_err());
    assert!(signed_in(&mut f, "alice", PASSWORD).is_some());
    assert_eq!(
        events(&f, &alice.id)[1..],
        [
            "account.state_changed by owner",
            "account.state_changed by operator",
        ]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_last_administrator_that_can_act_stays_one() {
    let mut f = Fixture::new();
    let first = NewAccount {
        administrator: true,
        ..person("first")
    };
    let second = NewAccount {
        administrator: true,
        ..person("second")
    };
    let first = f.store.create_account(OPERATOR, &first).unwrap();
    f.store.create_account(OPERATOR, &second).unwrap();
    made(&mut f, "member");
    f.store
        .set_account_state(OPERATOR, "member", AccountState::Disabled)
        .unwrap();
    f.store
        .set_account_state(OPERATOR, "second", AccountState::ReadOnly)
        .unwrap();
    for state in [AccountState::Disabled, AccountState::ReadOnly] {
        let refusal = refused(f.store.set_account_state(OPERATOR, "first", state));
        assert_eq!(refusal, "the last active administrator account stays one");
    }
    assert_eq!(
        f.store
            .account(OPERATOR, "first", false)
            .unwrap()
            .account
            .state,
        "active"
    );
    f.store
        .set_account_state(OPERATOR, "second", AccountState::Active)
        .unwrap();
    f.store
        .set_account_state(OPERATOR, "first", AccountState::Disabled)
        .unwrap();
    // an administrator does not disable the account it acts as
    let (_, credential) = token(&mut f, "second", true);
    let own = Authority::Administrator(&credential);
    assert_eq!(
        refused(
            f.store
                .set_account_state(own, "second", AccountState::Disabled)
        ),
        "cannot disable the active administrator"
    );
    let enabled = f
        .store
        .set_account_state(own, &first.id, AccountState::Active)
        .unwrap();
    assert_eq!(enabled.state, "active");
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_new_password_ends_what_the_account_was_signed_in_with() {
    let mut f = Fixture::new();
    let alice = NewAccount {
        administrator: true,
        ..person("alice")
    };
    let alice = f.store.create_account(OPERATOR, &alice).unwrap();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let session = signed_in(&mut f, "alice", PASSWORD).unwrap();
    let changed = "another password of the account under test";
    f.store
        .reset_local_password(&f.credential, &alice.id, changed)
        .unwrap();
    assert!(f.store.authenticate(&session.token).is_err());
    assert!(signed_in(&mut f, "alice", PASSWORD).is_none());
    assert!(signed_in(&mut f, "alice", changed).is_some());
    f.store
        .set_account_state(OPERATOR, "alice", AccountState::Disabled)
        .unwrap_err();
    assert_eq!(
        refused(
            f.store
                .reset_local_password(&f.credential, "nobody", changed)
        ),
        "unknown local account"
    );
    // the operator gives a locked administrator a password and its account back
    (f.client())
        .batch_execute("UPDATE alt_accounts SET state='disabled' WHERE administrator")
        .unwrap();
    f.store
        .recover_local_administrator("alice", PASSWORD, "locked out")
        .unwrap();
    let recovered = signed_in(&mut f, "alice", PASSWORD).unwrap();
    assert!(recovered.user.administrator && recovered.user.state == "active");
    let member = made(&mut f, "member");
    assert_eq!(
        refused(
            f.store
                .recover_local_administrator(&member.id, PASSWORD, "no administrator")
        ),
        "existing local administrator required"
    );
    assert_eq!(
        events(&f, &alice.id),
        [
            "account.created by operator",
            "password.set by owner",
            "account.state_changed by operator",
            "password.set by operator",
        ]
    );
    let written = texts(
        &f,
        "SELECT details::text FROM alt_account_events UNION ALL SELECT details::text FROM alt_instance_audit",
    );
    assert!(
        written
            .iter()
            .all(|line| !line.contains(PASSWORD) && !line.contains(changed))
    );
}
