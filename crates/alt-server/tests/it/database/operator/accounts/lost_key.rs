//! The email key file is gone: what the operator still does without it, and how
//! the instance is told that the key is lost and takes another.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL, age and real operator subprocesses"]
fn commands_that_digest_nothing_go_on_without_the_email_key_file_and_a_lost_key_is_replaced() {
    let (db, store, _admin) = instance();
    drop(store);
    let create = [
        "account-create",
        "--login",
        "alice",
        "--display-name",
        "Alice",
        "--administrator",
    ];
    db.ok_given(&create, &format!("{PASSWORD}\n"));
    let add = ["account-email-add", "alice", "--verified"];
    db.ok_given(&add, "a@example.com\n");
    let key = db.path("email.key");
    std::fs::remove_file(&key).unwrap();

    // what digests no address goes on: the instance is opened, read, changed, recovered and backed up
    assert_eq!(db.ok(&["health"])["ready"], true);
    assert_eq!(
        db.ok(&["account-list"])["accounts"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let shown = db.ok(&["account-show", "alice", "--private-emails"]);
    assert_eq!(shown["emails"][0]["email"], "a@example.com");
    db.ok(&["account-state", "alice", "read_only"]);
    db.ok(&["account-state", "alice", "active"]);
    let secret = db.path("recovered.token");
    db.ok(&["secret", "token", "--output", &secret]);
    let expires = (future() - 60_000).to_string();
    let recover = ["recover-local-token", "alice", "--secret", &secret];
    let until = ["--expires-unix-ms", &expires, "--reason", "the key is gone"];
    assert_eq!(db.ok(&[&recover[..], &until].concat())["recovered"], true);
    let offsite = alt_os::temp::tempdir().unwrap();
    let (_, recipient) = encryption_key(offsite.path());
    let backup = db.path("backup");
    // a backup is taken without the key: it says so where it is read and where it is watched
    let taken = db.run(&["backup", "--recipient", &recipient, "--output", &backup]);
    assert!(taken.status.success());
    let warned = String::from_utf8_lossy(&taken.stderr).into_owned();
    assert!(
        warned.contains("this backup holds no email key"),
        "{warned}"
    );
    let taken: alt_json::Value = alt_json::from_slice(&taken.stdout).unwrap();
    assert_eq!(
        (&taken["backup_created"], &taken["email_key"]),
        (&alt_json::json!(true), &alt_json::json!(false))
    );
    let manifest = std::fs::read_to_string(format!("{backup}/manifest.json")).unwrap();
    assert!(!manifest.contains("email.key"), "{manifest}");

    // what needs a digest says what to do about the file
    let more = ["account-email-add", "alice"];
    let said = failure(&db.run_given(&more, "b@example.com\n"));
    assert!(
        said.contains("the email key file the configuration names is not there: put it back from a backup, or where it is gone for good make a key of a new number in its place and tell the instance with email-key-lost"),
        "{said}"
    );
    let said = failure(&db.run(&["email-key-lost", "1"]));
    assert!(said.contains("is not there"), "{said}");

    // a key of the next number in its place; until the instance is told, the first is still asked for
    failure(&db.run(&["secret", "email-key", "--output", &key, "--number", "0"]));
    let made = ["secret", "email-key", "--output", &key, "--number", "2"];
    assert_eq!(db.ok(&made)["kind"], "email_key");
    assert!(std::fs::read_to_string(&key).unwrap().starts_with("2 "));
    let said = failure(&db.run_given(&more, "b@example.com\n"));
    assert!(
        said.contains("tell the instance with email-key-lost that a key is gone for good"),
        "{said}"
    );
    let told = db.ok(&["email-key-lost", "1"]);
    assert_eq!(
        told,
        alt_json::json!({"key":1,"digested_with":2,"addresses":1,"history_unmatched":0})
    );
    db.ok_given(&more, "b@example.com\n");
    let mut client = Client::connect(&db.dsn).unwrap();
    let keys = client.query(
        "SELECT digest_key::text FROM alt_account_emails ORDER BY email",
        &[],
    );
    let keys: Vec<String> = keys.unwrap().iter().map(|row| row.get(0)).collect();
    assert_eq!(keys, ["2", "2"]);
}
