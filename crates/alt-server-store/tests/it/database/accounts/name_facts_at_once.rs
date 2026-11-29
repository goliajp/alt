//! The facts of a name written by two connections at once, with nothing
//! locked for them by whoever writes: the table itself lets them in one after
//! the other, numbers them in that order, and holds each to what the other
//! committed.
use super::*;

const IN_ORDER: &str = "SELECT event FROM alt_name_events WHERE name='carol' ORDER BY sequence";

fn fact(account: &str, event: &str) -> String {
    format!(
        "INSERT INTO alt_name_events(name,account,event,occurred_at,recorded_at) VALUES('carol','{account}','{event}',1,1)"
    )
}

#[test]
#[ignore = "requires isolated PostgreSQL"]
fn two_facts_of_a_name_written_at_once_are_numbered_in_the_order_they_are_let_in() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let (mut first, mut second, mut watching) = (f.client(), f.client(), f.client());
    // the first has the name to itself before it writes its fact
    let held = "BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('alt_name_events carol', 0))";
    first.batch_execute(held).unwrap();
    let (taken, given_up) = (fact(&alice.id, "taken"), fact(&alice.id, "given_up"));
    std::thread::scope(|scope| {
        // the second begins its row before the first writes one, and waits for the name
        let waited = scope.spawn(move || second.batch_execute(&given_up));
        let waiting = "SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock' AND wait_event='advisory'";
        let mut waits = 0i64;
        for _ in 0..3000 {
            waits = watching.query_one(waiting, &[]).unwrap().get(0);
            if waits == 1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(waits, 1, "the second waits for the name");
        first.batch_execute(&format!("{taken}; COMMIT")).unwrap();
        // it is held to what the first committed: the name is taken, and may be given up
        waited.join().unwrap().unwrap();
    });
    assert_eq!(texts(&f, IN_ORDER), ["taken", "given_up"]);
}

#[test]
#[ignore = "requires isolated PostgreSQL"]
fn a_fact_of_a_name_is_not_written_by_a_transaction_that_sees_only_what_was_there_when_it_began() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let (mut first, mut second) = (f.client(), f.client());
    let began = "BEGIN ISOLATION LEVEL REPEATABLE READ; SELECT count(*) FROM alt_name_events";
    second.batch_execute(began).unwrap();
    first.batch_execute(&fact(&alice.id, "taken")).unwrap();
    // it does not see that the name was taken since, and would take it again
    let refused = second.batch_execute(&fact(&alice.id, "taken"));
    let said = refused.unwrap_err().to_string();
    assert!(
        said.contains("written at read committed, not at repeatable read"),
        "{said}"
    );
    second.batch_execute("ROLLBACK").unwrap();
    assert_eq!(texts(&f, IN_ORDER), ["taken"]);
}
