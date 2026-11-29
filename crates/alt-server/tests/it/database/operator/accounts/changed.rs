//! The kind and the state of an account as the operator changes them.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real operator subprocesses"]
fn the_kind_and_the_state_of_an_account_are_changed_and_grants_go_to_the_account_named() {
    let (db, mut store, admin) = instance();
    let create = [
        "account-create",
        "--login",
        "alice",
        "--display-name",
        "Alice",
    ];
    let alice = db.ok_given(&create, &format!("{PASSWORD}\n"));
    let id = alice["account"]["id"].as_str().unwrap();
    let grants = db.path("grants.json");
    std::fs::write(
        &grants,
        r#"{"read":true,"publish_records":false,"grants":[]}"#,
    )
    .unwrap();
    db.ok(&[
        "--credential",
        &admin,
        "grants",
        "repository",
        "alice",
        "--file",
        &grants,
    ]);
    let session = signed_in(&mut store, "alice", PASSWORD).unwrap();
    let credential = store.authenticate(&session.token).unwrap();
    assert!(store.repository_info(&credential, "repository").is_ok());
    let granted: String = (Client::connect(&db.dsn).unwrap())
        .query_one(
            "SELECT actor_id FROM alt_grants WHERE actor_id LIKE 'acct_%'",
            &[],
        )
        .unwrap()
        .get(0);
    assert_eq!(granted, id);

    assert_eq!(
        db.ok(&["account-state", "alice", "read_only"])["account"]["state"],
        "read_only"
    );
    assert!(store.authenticate(&session.token).is_err());
    assert_eq!(
        db.ok(&["account-state", id, "disabled"])["account"]["state"],
        "disabled"
    );
    assert!(signed_in(&mut store, "alice", PASSWORD).is_none());
    assert_eq!(
        db.ok(&["account-state", "alice", "active"])["account"]["state"],
        "active"
    );
    let said = failure(&db.run(&["account-state", "alice", "asleep"]));
    assert!(
        said.contains("operator action was refused: account state"),
        "{said}"
    );
    // the last administrator that can act stays one
    let said = failure(&db.run(&["account-state", "owner", "disabled"]));
    assert!(
        said.contains("the last active administrator account stays one"),
        "{said}"
    );

    let helper = [
        "account-create",
        "--login",
        "helper",
        "--display-name",
        "Helper",
        "--kind",
        "agent",
        "--no-password",
    ];
    let said = failure(&db.run(&helper));
    assert!(said.contains("name its parent"), "{said}");
    let made = db.ok(&[&helper[..], &["--parent", "alice"]].concat());
    assert_eq!(made["account"]["parent"], id);
    let said = failure(&db.run(&["account-kind", "alice", "service"]));
    assert!(
        said.contains("agent accounts stand under this account"),
        "{said}"
    );
    assert_eq!(
        db.ok(&["account-kind", "helper", "service"])["account"]["kind"],
        "service"
    );
    assert_eq!(
        db.ok(&["account-kind", "alice", "service"])["account"]["kind"],
        "service"
    );
    assert_eq!(
        db.ok(&["account-kind", "alice", "human"])["account"]["kind"],
        "human"
    );
    let said = failure(&db.run(&["account-kind", "alice", "managed"]));
    assert!(said.contains("managed from when it is made"), "{said}");
    let said = failure(&db.run(&["account-show", "nobody"]));
    assert!(
        said.contains("operator action was refused: unknown account"),
        "{said}"
    );
}
