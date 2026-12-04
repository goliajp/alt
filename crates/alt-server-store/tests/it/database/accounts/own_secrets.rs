//! The password an account changes itself, and the sessions it ends.
use super::own::{aged, proved, session, unconfirmed};
use super::*;
use alt_server_store::{Credential, Error};

const NEXT: &str = "the next password of an account";

/// a session of alice signed in by what names itself `device`
fn session_on(f: &mut Fixture, device: &str) -> Credential {
    let address = "127.0.0.1".parse().unwrap();
    let proof = (f.store)
        .verify_browser_password(&origin(), "alice", PASSWORD, address)
        .unwrap()
        .unwrap();
    let opened = (f.store)
        .open_browser_session(&origin(), proof, 3_600_000, Some(device))
        .unwrap()
        .unwrap();
    f.store.authenticate(&opened.token).unwrap()
}
fn alive(f: &mut Fixture, credential: &Credential) -> bool {
    f.store.principal(credential).is_ok()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_changes_its_password_its_other_sessions_end_and_its_tokens_stay() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    let human = Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    };
    let token = (f.store)
        .issue_local_token(&f.credential, "alice", &human, future(), false)
        .unwrap();
    let token = f.store.authenticate(&token).unwrap();
    let (here, elsewhere) = (session(&mut f, "alice"), session(&mut f, "alice"));
    aged(&f);
    // neither the password it has nor a proof a while ago: it is asked to prove itself
    assert!(unconfirmed(f.store.change_own_password(
        &here,
        &origin(),
        None,
        NEXT
    )));
    let proof = |f: &mut Fixture, own: &Credential, password: &str| {
        let from = "198.51.100.5".parse().unwrap();
        let attempt = f.store.admit_confirmation(own, &origin(), from).unwrap();
        attempt.check(password).unwrap()
    };
    assert!(proof(&mut f, &here, "not her password").is_none());
    let current = proof(&mut f, &here, PASSWORD).unwrap();
    assert_eq!(
        refused(
            f.store
                .change_own_password(&here, &origin(), Some(&current), "too short")
        ),
        "password: 12 characters at least, and 1024 bytes at most"
    );
    (f.store)
        .change_own_password(&here, &origin(), Some(&current), NEXT)
        .unwrap();
    // this session stays, the other ended at once, the token is what it was
    assert_eq!(
        (
            alive(&mut f, &here),
            alive(&mut f, &elsewhere),
            alive(&mut f, &token)
        ),
        (true, false, true)
    );
    assert!(signed_in(&mut f, "alice", PASSWORD).is_none());
    assert!(signed_in(&mut f, "alice", NEXT).is_some());
    assert_eq!(
        texts(
            &f,
            "SELECT actor||' '||(details->>'by')||' '||(details->>'other_sessions_ended')||' '||(details->>'credentials_revoked') FROM alt_account_events WHERE event='password.set'"
        ),
        [format!("{} self 1 false", alice.id)]
    );
    // a proof of the password that was is none for another change
    assert!(matches!(
        f.store
            .change_own_password(&here, &origin(), Some(&current), PASSWORD),
        Err(Error::Unauthorized)
    ));
    // a while after a proof the password it has is not asked for again
    (f.store)
        .change_own_password(&here, &origin(), None, PASSWORD)
        .unwrap();
    assert!(signed_in(&mut f, "alice", PASSWORD).is_some());
    // an account that does not sign in with a password is given none this way
    (f.client())
        .batch_execute("DELETE FROM alt_account_passwords")
        .unwrap();
    assert_eq!(
        refused(f.store.change_own_password(&here, &origin(), None, NEXT)),
        "this account does not sign in with a password"
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_is_shown_what_it_is_signed_in_with_and_ends_the_others_after_a_proof() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    made(&mut f, "alice");
    made(&mut f, "bob");
    let first = session_on(&mut f, "A browser on a desk");
    let second = session_on(&mut f, "A browser\u{7} on a phone");
    let third = session_on(&mut f, "A third browser");
    let strangers = session(&mut f, "bob");
    let shown = f.store.browser_sessions(&first, &origin()).unwrap();
    let devices: Vec<(Option<&str>, bool)> = (shown.iter())
        .map(|session| (session.device.as_deref(), session.current))
        .collect();
    assert_eq!(
        devices,
        [
            (Some("A browser on a desk"), true),
            (Some("A browser on a phone"), false),
            (Some("A third browser"), false),
        ]
    );
    assert!(shown.iter().all(|session| {
        session.last_used_at_unix_ms.as_deref() == Some(session.created_at_unix_ms.as_str())
    }));
    // the session of another account is none of hers to end
    let of_bob = f.store.browser_sessions(&strangers, &origin()).unwrap();
    assert!(matches!(
        f.store
            .revoke_browser_session(&first, &origin(), &of_bob[0].id),
        Err(Error::Unauthorized)
    ));
    let (second_id, third_id) = (shown[1].id.clone(), shown[2].id.clone());
    // another of her own ends only a while after a proof; the one that asks ends itself without
    aged(&f);
    assert!(unconfirmed(f.store.revoke_browser_session(
        &first,
        &origin(),
        &second_id
    )));
    assert!(unconfirmed(
        f.store.revoke_other_browser_sessions(&first, &origin())
    ));
    assert!(alive(&mut f, &second));
    (f.store)
        .revoke_browser_session(&third, &origin(), &third_id)
        .unwrap();
    assert!(!alive(&mut f, &third));
    proved(&mut f, &first, PASSWORD);
    (f.store)
        .revoke_browser_session(&first, &origin(), &second_id)
        .unwrap();
    assert!(!alive(&mut f, &second));
    let again = session_on(&mut f, "A fourth browser");
    assert_eq!(
        f.store
            .revoke_other_browser_sessions(&first, &origin())
            .unwrap(),
        1
    );
    assert_eq!(
        (
            alive(&mut f, &first),
            alive(&mut f, &again),
            alive(&mut f, &strangers)
        ),
        (true, false, true)
    );
    assert_eq!(
        f.store.browser_sessions(&first, &origin()).unwrap().len(),
        1
    );
}

/// A terminal is given a credential by a session that proved to be its
/// account a while ago at most. Refusing the terminal needs no proof.
#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_terminal_is_approved_only_a_while_after_the_session_proved_to_be_its_account() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    made(&mut f, "alice");
    let own = session(&mut f, "alice");
    let peer = "127.0.0.1".parse().unwrap();
    let begun = |f: &mut Fixture, device: &str, code: &str| {
        let token = alt_browser_auth::token().unwrap();
        let digest = alt_server_store::cloud_credential_digest(&token).unwrap();
        let device = device.repeat(64);
        (f.store
            .begin_device_authorization(&origin(), &device, code, &digest, peer))
        .unwrap();
        token
    };
    let (first, second) = (
        begun(&mut f, "a", "ABCD-2345"),
        begun(&mut f, "b", "BCDF-2345"),
    );
    aged(&f);
    let decide = |f: &mut Fixture, code: &str, allow: bool, token: &str| {
        (f.store).decide_device_authorization(&own, &origin(), code, allow, token, None)
    };
    assert!(unconfirmed(decide(&mut f, "ABCD-2345", true, &first)));
    assert!(f.store.authenticate(&first).is_err());
    assert_eq!(
        decide(&mut f, "BCDF-2345", false, &second).unwrap().state,
        "denied"
    );
    proved(&mut f, &own, PASSWORD);
    assert_eq!(
        decide(&mut f, "ABCD-2345", true, &first).unwrap().state,
        "approved"
    );
}
