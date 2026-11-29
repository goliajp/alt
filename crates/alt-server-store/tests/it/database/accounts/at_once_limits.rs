//! What an account does only so often is counted where two requests ask for
//! it at the same time: each on a connection of its own, and each made to
//! wait until the other is under way too, no more of them go through than may.
use super::own::{proved, session};
use super::*;
use alt_server_store::{Error, Store, UNVERIFIED_EMAILS};

/// Runs `first` and `second` at once, each with a store of its own, while a
/// third connection holds what `held` locks: it lets go only when both wait
/// for it, so that neither is done before the other began. `second` begins
/// once `first` waits: they are let on in the order they came to wait.
fn both<A: Send, B: Send>(
    f: &Fixture,
    held: &str,
    first: impl FnOnce(&mut Store) -> A + Send,
    second: impl FnOnce(&mut Store) -> B + Send,
) -> (A, B) {
    let (mut one, mut other) = (f.reopen(), f.reopen());
    one.email_keys(Some(email_keys()));
    other.email_keys(Some(email_keys()));
    let (mut holder, mut watching) = (f.client(), f.client());
    holder.batch_execute(&format!("BEGIN; {held}")).unwrap();
    let waiting = "SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock'";
    let mut waits = |many: i64| {
        let mut waits = 0i64;
        for _ in 0..3000 {
            waits = watching.query_one(waiting, &[]).unwrap().get(0);
            if waits == many {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        waits
    };
    std::thread::scope(|scope| {
        let first = scope.spawn(move || first(&mut one));
        let one_waits = waits(1);
        let second = scope.spawn(move || second(&mut other));
        let both_wait = waits(2);
        holder.batch_execute("COMMIT").unwrap();
        assert_eq!(
            (one_waits, both_wait),
            (1, 2),
            "both wait for what is held before either goes on"
        );
        (first.join().unwrap(), second.join().unwrap())
    })
}
/// what locks the row of the account `id`
fn account(id: &str) -> String {
    format!("SELECT 1 FROM alt_accounts WHERE id='{id}' FOR UPDATE")
}
/// how many of the two went through, and that the other was told when to come again
fn through<T>(done: (alt_server_store::Result<T>, alt_server_store::Result<T>)) -> usize {
    let done = [done.0.map(drop), done.1.map(drop)];
    for refused in done.iter().filter(|done| done.is_err()) {
        assert!(
            matches!(refused, Err(Error::Attempts(left)) if *left > 0),
            "{refused:?}"
        );
    }
    done.iter().filter(|done| done.is_ok()).count()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn two_changes_of_a_password_at_once_are_not_one_more_than_an_hour_takes() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    let own = session(&mut f, "alice");
    for change in 0..4 {
        let next = format!("the next password of an account {change}");
        (f.store)
            .change_own_password(&own, &origin(), None, &next)
            .unwrap();
    }
    let o = origin();
    let change = |next: &'static str| {
        let (own, o) = (own.clone(), o.clone());
        move |store: &mut Store| store.change_own_password(&own, &o, None, next)
    };
    let done = both(
        &f,
        &account(&alice.id),
        change("one password asked for at once"),
        change("another password asked for at once"),
    );
    assert_eq!(through(done), 1);
    let changes = "SELECT count(*)::text FROM alt_account_events WHERE event='password.set' AND details->>'by'='self'";
    assert_eq!(texts(&f, changes), ["5"]);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn two_login_names_taken_at_once_are_not_one_more_than_thirty_days_take() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    let own = session(&mut f, "alice");
    proved(&mut f, &own, PASSWORD);
    let o = origin();
    f.store.set_own_login_name(&own, &o, "alice-b").unwrap();
    let rename = |name: &'static str| {
        let (own, o) = (own.clone(), o.clone());
        move |store: &mut Store| store.set_own_login_name(&own, &o, name)
    };
    let done = both(
        &f,
        &account(&alice.id),
        rename("alice-c"),
        rename("alice-d"),
    );
    assert_eq!(through(done), 1);
    let given_up = format!(
        "SELECT count(*)::text FROM alt_name_events WHERE account='{}' AND event='given_up'",
        alice.id
    );
    assert_eq!(texts(&f, &given_up), ["2"]);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn two_addresses_added_at_once_are_not_one_more_than_wait_to_be_verified() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    let own = session(&mut f, "alice");
    proved(&mut f, &own, PASSWORD);
    let o = origin();
    for waiting in 1..UNVERIFIED_EMAILS {
        let address = format!("waiting-{waiting}@example.com");
        f.store.add_own_email(&own, &o, &address).unwrap();
    }
    let add = |address: &'static str| {
        let (own, o) = (own.clone(), o.clone());
        move |store: &mut Store| store.add_own_email(&own, &o, address)
    };
    let (one, other) = both(
        &f,
        &account(&alice.id),
        add("at-once-a@example.com"),
        add("at-once-b@example.com"),
    );
    let refused: Vec<&str> = [one, other]
        .into_iter()
        .filter_map(|done| done.err())
        .map(|error| match error {
            Error::Precondition(why) => why,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].contains("wait to be verified"), "{refused:?}");
    let waiting = "SELECT count(*)::text FROM alt_account_emails WHERE verified_at IS NULL";
    assert_eq!(texts(&f, waiting), [UNVERIFIED_EMAILS.to_string()]);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn two_attempts_to_prove_an_account_at_once_are_not_one_more_than_a_minute_takes() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    made(&mut f, "alice");
    let own = session(&mut f, "alice");
    let o = origin();
    let from: std::net::IpAddr = "198.51.100.77".parse().unwrap();
    // ten a minute from one address: nine are made
    for _ in 0..9 {
        f.store.admit_confirmation(&own, &o, from).unwrap();
    }
    let attempt = || {
        let (own, o) = (own.clone(), o.clone());
        move |store: &mut Store| store.admit_confirmation(&own, &o, from).map(drop)
    };
    let held = "LOCK TABLE alt_login_budgets IN ACCESS EXCLUSIVE MODE";
    assert_eq!(through(both(&f, held, attempt(), attempt())), 1);
    // the one that was refused is not counted: ten were let through
    let counted = "SELECT attempts::text FROM alt_login_budgets WHERE key LIKE 'confirm-at:%'";
    assert_eq!(texts(&f, counted), ["10"]);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn two_switches_of_whether_an_address_counts_at_once_are_not_one_more_than_a_day_takes() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    (f.store)
        .add_account_email(OPERATOR, "alice", "a@example.com", true)
        .unwrap();
    let own = session(&mut f, "alice");
    proved(&mut f, &own, PASSWORD);
    let o = origin();
    assert_eq!(alt_server_store::SWITCHES, 4);
    for counts in [false, true, false] {
        (f.store)
            .set_own_email_attributes_commits(&own, &o, "a@example.com", counts)
            .unwrap();
    }
    // It does not count now. One asks for it to count, which is the fourth
    // switch; the other, let on after it, for it not to, which is a fifth.
    let switch = |counts: bool| {
        let (own, o) = (own.clone(), o.clone());
        move |store: &mut Store| {
            store.set_own_email_attributes_commits(&own, &o, "a@example.com", counts)
        }
    };
    let (on, off) = both(&f, &account(&alice.id), switch(true), switch(false));
    on.unwrap();
    assert!(
        matches!(off, Err(Error::Attempts(left)) if left > 0),
        "{:?}",
        off.map(drop)
    );
    let switches = "SELECT count(*)::text FROM alt_account_events WHERE event='email.attributes_commits_changed'";
    assert_eq!(texts(&f, switches), ["4"]);
    assert_eq!(
        texts(
            &f,
            "SELECT attributes_commits::text FROM alt_account_emails"
        ),
        ["true"]
    );
}
