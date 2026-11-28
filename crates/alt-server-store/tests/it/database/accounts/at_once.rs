//! What the tables hold where two transactions change one account at the same time.
use super::constraints::{digest, id, three};
use super::*;

/// Two transactions change the addresses of one account at once, each so that
/// what it sees itself is in order: the first gives up the only verified
/// address, the second verifies another and makes it no primary. Each has its
/// check run before the other has committed.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn two_transactions_at_once_leave_an_account_one_primary_address() {
    let f = Fixture::new();
    three(&f);
    let a = id(1);
    let rows = format!(
        "INSERT INTO alt_account_emails(account,email,email_digest,digest_key,added_at,verified_at,is_primary) VALUES('{a}','a@example.com','{}',1,1,1,true),('{a}','b@example.com','{}',1,1,NULL,false)",
        digest('1'),
        digest('2')
    );
    f.client().batch_execute(&rows).unwrap();
    let (mut first, mut second, mut watching) = (f.client(), f.client(), f.client());
    let waiter: i32 = (second.query_one("SELECT pg_backend_pid()", &[]).unwrap()).get(0);
    first
        .batch_execute("BEGIN; DELETE FROM alt_account_emails WHERE email='a@example.com'; SET CONSTRAINTS ALL IMMEDIATE")
        .unwrap();
    let (tell, told) = std::sync::mpsc::channel();
    let other = std::thread::spawn(move || {
        let done = second.batch_execute("BEGIN; UPDATE alt_account_emails SET verified_at=1 WHERE email='b@example.com'; SET CONSTRAINTS ALL IMMEDIATE; COMMIT");
        tell.send(()).unwrap();
        done.map_err(|error| {
            error
                .as_server()
                .and_then(|server| server.constraint.clone())
        })
    });
    // the second waits for the first, which has the account; were it not to
    // wait, it would be done before the first commits
    let mut waited = false;
    while !waited && told.try_recv().is_err() {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let waits = "SELECT EXISTS(SELECT 1 FROM pg_locks WHERE pid=$1 AND NOT granted)";
        waited = watching.query_one(waits, &[&waiter]).unwrap().get(0);
    }
    first.batch_execute("COMMIT").unwrap();
    let second = other.join().unwrap();
    let left = watching
        .query_one(
            "SELECT count(*) FILTER (WHERE verified_at IS NOT NULL),count(*) FILTER (WHERE is_primary) FROM alt_account_emails WHERE account=$1",
            &[&a],
        )
        .unwrap();
    let left: (i64, i64) = (left.get(0), left.get(1));
    assert_eq!(
        (waited, second, left),
        (
            true,
            Err(Some("alt_account_emails_one_primary".into())),
            (0, 0)
        ),
        "waited, what the second was told, verified and primary addresses left"
    );
}

/// A request in flight holds the row of the instance shared until it is done.
/// A change of the addresses of an account takes that row shared as well, and
/// the account alone for itself: it does not wait for the request to end.
#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_change_of_addresses_waits_for_no_request_of_anyone_else() {
    let mut f = Fixture::new();
    made(&mut f, "alice");
    let mut request = f.client();
    request
        .batch_execute("BEGIN; SELECT 1 FROM alt_instance WHERE singleton FOR SHARE")
        .unwrap();
    let mut store = f.reopen();
    store.email_keys(Some(crate::database::email_keys()));
    let (tell, told) = std::sync::mpsc::channel();
    let changing = std::thread::spawn(move || {
        let added = store.add_account_email(OPERATOR, "alice", "a@example.com", true);
        tell.send(()).unwrap();
        added.map(|account| account.id)
    });
    let mut watching = f.client();
    let mut waited = false;
    while !waited && told.try_recv().is_err() {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let waits = "SELECT EXISTS(SELECT 1 FROM pg_locks l JOIN pg_stat_activity a ON a.pid=l.pid WHERE a.datname=current_database() AND NOT l.granted)";
        waited = watching.query_one(waits, &[]).unwrap().get(0);
    }
    request.batch_execute("COMMIT").unwrap();
    let added = changing.join().unwrap();
    assert!(!waited && added.is_ok(), "waited: {waited}, {added:?}");
}

/// Two accounts verify one address at the same moment. Whoever comes first
/// removes what the other had of the address and writes a fact about the
/// other's account, while the other holds its own account and waits for the
/// address: were an account held so that no fact about it could be written,
/// each would wait for the other and the database would end one of them.
#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn two_accounts_that_verify_one_address_at_once_do_not_wait_for_each_other() {
    let mut f = Fixture::new();
    for login in ["alice", "bob"] {
        made(&mut f, login);
        (f.store)
            .add_account_email(OPERATOR, login, "shared@example.com", false)
            .unwrap();
    }
    // both are held up where they come for the rows of the address, each with its account
    let mut holding = f.client();
    holding
        .batch_execute(
            "BEGIN; SELECT 1 FROM alt_account_emails WHERE email='shared@example.com' FOR UPDATE",
        )
        .unwrap();
    let mut watching = f.client();
    let mut waiting = |count: i64| {
        let waits = "SELECT count(DISTINCT l.pid) FROM pg_locks l JOIN pg_stat_activity a ON a.pid=l.pid WHERE a.datname=current_database() AND NOT l.granted";
        while watching.query_one(waits, &[]).unwrap().get::<_, i64>(0) < count {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    let mut verifying = Vec::new();
    for (count, login) in [(1, "bob"), (2, "alice")] {
        let mut store = f.reopen();
        store.email_keys(Some(crate::database::email_keys()));
        verifying.push(std::thread::spawn(move || {
            let verified = store.verify_account_email(OPERATOR, login, "shared@example.com");
            verified.map(|account| account.login_name)
        }));
        waiting(count);
    }
    holding.batch_execute("COMMIT").unwrap();
    let mut outcomes: Vec<String> = (verifying.into_iter())
        .map(|verifying| match verifying.join().unwrap() {
            Ok(login) => format!("{login} verified it"),
            Err(alt_server_store::Error::Precondition(why)) => why.to_owned(),
            Err(other) => format!("{other}"),
        })
        .collect();
    outcomes.sort();
    let verified = &outcomes[1];
    assert!(
        outcomes[0] == "address is verified by another account"
            && (verified == "alice verified it" || verified == "bob verified it"),
        "{outcomes:?}"
    );
    assert_eq!(
        texts(
            &f,
            "SELECT count(*)::text FROM alt_account_emails WHERE email='shared@example.com'"
        ),
        ["1"]
    );
}
