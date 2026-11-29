//! The login names of accounts as facts: every time one was taken or given up
//! stays, the row of a name is what its facts come to, and an account takes
//! another name only so often.
use super::own::{proved, session};
use super::*;
use alt_server_store::{Error, RENAMED_WITHIN_MS, RENAMES};

/// the facts of the names of `account` in order: the name and what happened to it
fn facts(f: &Fixture, account: &str) -> Vec<String> {
    let rows = f.client().query(
        "SELECT name||' '||event FROM alt_name_events WHERE account=$1 ORDER BY sequence",
        &[&account],
    );
    rows.unwrap().iter().map(|row| row.get(0)).collect()
}
/// every fact of a name happened this long before it did
fn earlier(f: &Fixture, by: i64) {
    let aged = format!(
        "ALTER TABLE alt_name_events DISABLE TRIGGER alt_name_events_append_only; UPDATE alt_name_events SET occurred_at=occurred_at-{by},recorded_at=recorded_at-{by}; UPDATE alt_names SET claimed_at=claimed_at-{by},retired_at=retired_at-{by}; ALTER TABLE alt_name_events ENABLE TRIGGER alt_name_events_append_only"
    );
    f.client().batch_execute(&aged).unwrap();
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn every_use_of_a_login_name_is_a_fact_and_the_row_of_the_name_is_what_they_come_to() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    let bob = made(&mut f, "bob");
    assert_eq!(facts(&f, &alice.id), ["alice taken"]);
    let own = session(&mut f, "alice");
    proved(&mut f, &own, PASSWORD);
    let o = origin();
    let rename = |f: &mut Fixture, name: &str| f.store.set_own_login_name(&own, &o, name);
    // she takes another name, the one she has (which is no change), and the first again
    rename(&mut f, "alice-b").unwrap();
    rename(&mut f, "alice-b").unwrap();
    rename(&mut f, "alice").unwrap();
    let twice = [
        "alice taken",
        "alice given_up",
        "alice-b taken",
        "alice-b given_up",
        "alice taken",
    ];
    assert_eq!(facts(&f, &alice.id), twice);
    // a name of another, and one she may not have, change nothing
    assert_eq!(refused(rename(&mut f, "bob")), "login name is taken");
    assert_eq!(facts(&f, &alice.id), twice);
    assert_eq!(facts(&f, &bob.id), ["bob taken"]);

    // twice in thirty days: the third time says how long until she may
    assert_eq!(RENAMES, 2);
    let Err(Error::Attempts(left)) = rename(&mut f, "alice-c") else {
        panic!("a third name in thirty days was taken");
    };
    let month = RENAMED_WITHIN_MS as u64;
    assert!(left > month - 60_000 && left <= month, "{left}");
    assert_eq!(facts(&f, &alice.id), twice);
    // the name she has is no change, and is not refused for how often she changed
    assert_eq!(rename(&mut f, "alice").unwrap().login_name, "alice");
    // a day short of thirty she still may not; past them she may
    earlier(&f, RENAMED_WITHIN_MS - 86_400_000);
    assert!(matches!(rename(&mut f, "alice-c"), Err(Error::Attempts(left)) if left <= 86_400_000));
    earlier(&f, 86_400_000);
    assert_eq!(rename(&mut f, "alice-b").unwrap().login_name, "alice-b");
    assert_eq!(facts(&f, &alice.id).len(), 7);

    // The facts are only added to, and say who went by a name at a time: she
    // went by alice-b between her two times as alice, and goes by it again.
    let refused = (f.client()).batch_execute("UPDATE alt_name_events SET occurred_at=0");
    assert!(refused.unwrap_err().to_string().contains("only added to"));
    assert_eq!(
        texts(
            &f,
            "SELECT string_agg(event,',' ORDER BY sequence) FROM alt_name_events WHERE name='alice-b'"
        ),
        ["taken,given_up,taken"]
    );
    assert_eq!(
        texts(
            &f,
            "SELECT bool_and(later)::text FROM (SELECT occurred_at<=lead(occurred_at,1,occurred_at) OVER (ORDER BY sequence) AS later FROM alt_name_events WHERE name='alice-b') told"
        ),
        ["true"]
    );
    // The rows of the names are derived: emptied and made again of the facts
    // alone, they are row for row the rows there were.
    let there = "SELECT name||' '||COALESCE(account,'-')||' '||COALESCE(organization,'-')||' '||claimed_at||' '||COALESCE(retired_at::text,'held') FROM alt_names ORDER BY name";
    let rows = texts(&f, there);
    assert_eq!(rows.len(), 3);
    assert!(
        rows[0].starts_with("alice ") && !rows[0].ends_with("held"),
        "{rows:?}"
    );
    assert!(
        rows[1].starts_with("alice-b ") && rows[1].ends_with("held"),
        "{rows:?}"
    );
    f.client().batch_execute("DELETE FROM alt_names").unwrap();
    assert_eq!(texts(&f, there), [""; 0]);
    assert_eq!(f.store.names_of_facts().unwrap(), 3);
    assert_eq!(texts(&f, there), rows);
    // and so are rows that were changed to say something else
    let wrong = "UPDATE alt_names SET retired_at=1 WHERE name='alice-b'; UPDATE alt_names SET claimed_at=2 WHERE name='bob'";
    f.client().batch_execute(wrong).unwrap();
    assert_ne!(texts(&f, there), rows);
    assert_eq!(f.store.names_of_facts().unwrap(), 3);
    assert_eq!(texts(&f, there), rows);
    // she still signs in by the name she has, and the name she gave up still leads to her
    assert_eq!(rename(&mut f, "alice-b").unwrap().login_name, "alice-b");
}

#[test]
#[ignore = "requires isolated PostgreSQL"]
fn the_facts_of_a_name_are_of_one_holder_and_take_it_and_give_it_up_in_turn() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let bob = made(&mut f, "bob");
    let fact = |f: &Fixture, name: &str, account: &str, event: &str| {
        let added = f.client().execute(
            "INSERT INTO alt_name_events(name,account,event,occurred_at,recorded_at) VALUES($1,$2,$3,1,1)",
            &[&name, &account, &event],
        );
        added.map(drop).map_err(|error| error.to_string())
    };
    let refused = |added: std::result::Result<(), String>, constraint: &str| {
        let said = added.unwrap_err();
        assert!(said.contains(constraint), "{said}");
    };
    // a fact names no row of the names: a name no row has is taken by a fact alone
    fact(&f, "carol", &alice.id, "taken").unwrap();
    refused(fact(&f, "carol", &alice.id, "taken"), "twice in a row");
    refused(fact(&f, "carol", &bob.id, "given_up"), "of another holder");
    fact(&f, "carol", &alice.id, "given_up").unwrap();
    refused(fact(&f, "carol", &alice.id, "given_up"), "twice in a row");
    refused(fact(&f, "carol", &bob.id, "taken"), "of another holder");
    // the first fact of a name takes it, and a name is one that could be a login name
    refused(fact(&f, "dave", &bob.id, "given_up"), "twice in a row");
    refused(
        fact(&f, "Dave", &bob.id, "taken"),
        "alt_name_events_name_check",
    );
    // the name of an account, as it was made
    refused(fact(&f, "alice", &bob.id, "given_up"), "of another holder");
    refused(fact(&f, "alice", &alice.id, "taken"), "twice in a row");
}
