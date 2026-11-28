//! Pushes the database ends a statement of: for what the statement did, which
//! whoever runs the server is told, or for the row other work held, which is
//! no failure of what is stored.
use super::*;

/// Makes every insertion of a request do `this` first.
fn before_a_request(db: &OperatorDb, this: &str) {
    let made = format!(
        "CREATE FUNCTION first() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN {this}; RETURN NEW; END $$; CREATE TRIGGER first BEFORE INSERT ON alt_requests FOR EACH ROW EXECUTE FUNCTION first()"
    );
    let mut client = Client::connect(&db.dsn).unwrap();
    client.batch_execute(&made).unwrap();
}

/// what creates a branch at a commit of the empty tree
fn one() -> Vec<u8> {
    let none = hash(ObjectKind::Tree, b"");
    creating("one", &none, &[entry(2, b"", b"")])
}

/// The database refuses a statement of the publication: the error it gave is
/// in the log, and nothing of it in what the push is told.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_the_database_refuses_a_statement_of_is_logged_with_the_error() {
    let (db, token) = instance();
    let server = ObservedServer::start(&db);
    before_a_request(&db, "RAISE EXCEPTION 'no request is taken'");
    let report = push(&server, &token, &one());
    assert!(
        report.contains(&format!("ng refs/heads/one {TOLD}")),
        "{report}"
    );
    assert!(!report.contains("no request is taken"), "{report}");
    let failed = failure(server);
    let error = failed["error"].as_str().unwrap();
    assert!(error.starts_with("database: "), "{failed}");
    assert!(
        error.contains("no request is taken") && error.contains("P0001"),
        "{failed}"
    );
    assert!(failed["segment"].is_null(), "{failed}");
}

/// A statement of the publication waits for no lock and runs for longer than
/// a statement has: coming again would find the same, and the push is sent to
/// whoever runs the server, who finds in the log that the database ended the
/// statement for its time.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_whose_statement_runs_out_its_own_time_is_logged_and_not_told_to_push_again() {
    let (db, token) = instance();
    let server = ObservedServer::start(&db);
    before_a_request(&db, "PERFORM pg_sleep(60)");
    let report = push(&server, &token, &one());
    assert!(
        report.contains(&format!("ng refs/heads/one {TOLD}")),
        "{report}"
    );
    let failed = failure(server);
    let error = failed["error"].as_str().unwrap();
    assert!(
        error.starts_with("database: ") && error.contains("57014"),
        "{failed}"
    );
}

/// The row of the repository is held for longer than a statement of the
/// server waits for it: the push is told to come again, and the log has no
/// failure of what is stored.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_that_waits_out_the_row_of_its_repository_is_no_failure_of_what_is_stored() {
    let (db, token) = instance();
    let server = ObservedServer::start(&db);
    let mut client = Client::connect(&db.dsn).unwrap();
    let mut holding = client.transaction().unwrap();
    holding.query_one(HELD, &[]).unwrap();
    let report = push(&server, &token, &one());
    let told = "ng refs/heads/one the repository was held by other work for as long as a push waits; push again";
    assert!(report.contains(told), "{report}");
    holding.rollback().unwrap();
    let log = Log::of(server);
    let ended = log.of_event("response.ended");
    let pushes = ended
        .iter()
        .filter(|line| line["fields"]["route"] == "git_receive")
        .count();
    assert_eq!(pushes, 1, "{ended:?}");
    let failed = log.of_event("storage.failed");
    assert!(failed.is_empty(), "{failed:?}");
}
