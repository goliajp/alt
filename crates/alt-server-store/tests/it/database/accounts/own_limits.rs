//! What an account does to itself only so often: it proves to be itself, and
//! changes its password. Nobody who is not signed in to it spends what it may.
use super::own::{aged, session};
use super::*;
use alt_server_store::{Credential, Error};

const NEXT: &str = "the next password of an account";

/// the login of alice is guessed at from as many networks as fill what everyone may guess in a minute
fn guessed_out(f: &mut Fixture) {
    for network in 0..6 {
        for host in 1..=2 {
            for _ in 0..10 {
                let from = format!("203.0.{network}.{host}").parse().unwrap();
                let _ = (f.store).admit_browser_password(&origin(), "alice", "a guess", from);
            }
        }
    }
    let from = "198.51.100.200".parse().unwrap();
    let refused = (f.store).admit_browser_password(&origin(), "alice", PASSWORD, from);
    assert!(matches!(refused, Err(Error::Attempts(_))));
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_whose_login_is_guessed_out_still_proves_itself_ends_its_sessions_and_changes_its_password()
 {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    made(&mut f, "alice");
    let (own, elsewhere) = (session(&mut f, "alice"), session(&mut f, "alice"));
    aged(&f);
    guessed_out(&mut f);
    // signed in, she proves to be herself: the count of the guesses is none of hers
    let from = "198.51.100.77".parse().unwrap();
    let prove = |f: &mut Fixture, own: &Credential, password: &str| {
        let attempt = f.store.admit_confirmation(own, &origin(), from)?;
        attempt.check(password)
    };
    assert!(prove(&mut f, &own, "not her password").unwrap().is_none());
    let proof = prove(&mut f, &own, PASSWORD).unwrap().unwrap();
    f.store.confirm_identity(&own, &origin(), &proof).unwrap();
    // she ends the session she does not know, and changes her password by the one she has
    assert_eq!(
        (f.store.revoke_other_browser_sessions(&own, &origin())).unwrap(),
        1
    );
    assert!(f.store.principal(&elsewhere).is_err());
    guessed_out(&mut f);
    let current = prove(&mut f, &own, PASSWORD).unwrap().unwrap();
    (f.store)
        .change_own_password(&own, &origin(), Some(&current), NEXT)
        .unwrap();

    // Her own attempts are counted for her account and where she asks from:
    // ten a minute, and the next is told when to come again and is not counted.
    // No count of the sign-ins was written by them.
    let before = texts(
        &f,
        "SELECT count(*)::text FROM alt_login_budgets WHERE key LIKE 'account%' OR key LIKE 'login%'",
    );
    for _ in 0..7 {
        assert!(prove(&mut f, &own, "not her password").unwrap().is_none());
    }
    assert!(matches!(prove(&mut f, &own, NEXT), Err(Error::Attempts(left)) if left <= 60_000));
    let after = texts(
        &f,
        "SELECT count(*)::text FROM alt_login_budgets WHERE key LIKE 'account%' OR key LIKE 'login%'",
    );
    assert_eq!(before, after);
    assert_eq!(
        texts(
            &f,
            "SELECT attempts::text FROM alt_login_budgets WHERE key LIKE 'confirm-at:%'"
        ),
        ["10"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_changes_its_own_password_five_times_an_hour_whether_or_not_it_is_asked_for_the_one_it_has()
 {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    let own = session(&mut f, "alice");
    // signed in just now, she is asked for no password: each change is counted all the same
    for change in 0..5 {
        let next = format!("{NEXT} {change}");
        (f.store)
            .change_own_password(&own, &origin(), None, &next)
            .unwrap();
    }
    let sixth = (f.store).change_own_password(&own, &origin(), None, NEXT);
    assert!(matches!(sixth, Err(Error::Attempts(left)) if left > 3_540_000 && left <= 3_600_000));
    let changes = "SELECT count(*)::text FROM alt_account_events WHERE event='password.set' AND details->>'by'='self'";
    assert_eq!(texts(&f, changes), ["5"]);
    // a password an administrator sets is none of the five; an hour after the first, she may again
    let administrator = f.credential.clone();
    (f.store)
        .reset_local_password(&administrator, "alice", "a password the operator set")
        .unwrap();
    let own = signed_in(&mut f, "alice", "a password the operator set").unwrap();
    let own = f.store.authenticate(&own.token).unwrap();
    assert!(matches!(
        f.store.change_own_password(&own, &origin(), None, NEXT),
        Err(Error::Attempts(_))
    ));
    let aged = format!(
        "ALTER TABLE alt_account_events DISABLE TRIGGER alt_account_events_append_only; UPDATE alt_account_events SET occurred_at=occurred_at-3600000 WHERE sequence=(SELECT min(sequence) FROM alt_account_events WHERE account='{}' AND event='password.set' AND details->>'by'='self'); ALTER TABLE alt_account_events ENABLE TRIGGER alt_account_events_append_only",
        alice.id
    );
    f.client().batch_execute(&aged).unwrap();
    (f.store)
        .change_own_password(&own, &origin(), None, NEXT)
        .unwrap();
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_switches_whether_an_address_counts_four_times_a_day_and_each_address_by_itself() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    for address in ["a@example.com", "b@example.com"] {
        (f.store)
            .add_account_email(OPERATOR, "alice", address, true)
            .unwrap();
    }
    let own = session(&mut f, "alice");
    super::own::proved(&mut f, &own, PASSWORD);
    let o = origin();
    let switch = |f: &mut Fixture, address: &str, counts: bool| {
        (f.store).set_own_email_attributes_commits(&own, &o, address, counts)
    };
    // off and on twice: four switches; asked for what it is already is none
    for counts in [false, false, true, false, true, true] {
        switch(&mut f, "a@example.com", counts).unwrap();
    }
    let fifth = switch(&mut f, "a@example.com", false);
    let day = alt_server_store::SWITCHED_WITHIN_MS as u64;
    assert_eq!(day, 86_400_000);
    assert!(matches!(fifth, Err(Error::Attempts(left)) if left > day - 60_000 && left <= day));
    // nothing was written by what was refused, and what it is already is still no switch
    let periods = "SELECT string_agg(event,',' ORDER BY sequence) FROM alt_email_attribution_events WHERE email_digest=(SELECT email_digest FROM alt_account_emails WHERE email='a@example.com')";
    assert_eq!(texts(&f, periods), ["began,ended,began,ended,began"]);
    switch(&mut f, "a@example.com", true).unwrap();
    // the other address has switches of its own
    switch(&mut f, "b@example.com", false).unwrap();
    // a day after the first of the four she may again
    let aged = format!(
        "ALTER TABLE alt_account_events DISABLE TRIGGER alt_account_events_append_only; UPDATE alt_account_events SET occurred_at=occurred_at-86400000 WHERE sequence=(SELECT min(sequence) FROM alt_account_events WHERE account='{}' AND event='email.attributes_commits_changed'); ALTER TABLE alt_account_events ENABLE TRIGGER alt_account_events_append_only",
        alice.id
    );
    f.client().batch_execute(&aged).unwrap();
    switch(&mut f, "a@example.com", false).unwrap();
    assert!(matches!(
        switch(&mut f, "a@example.com", true),
        Err(Error::Attempts(_))
    ));
}
