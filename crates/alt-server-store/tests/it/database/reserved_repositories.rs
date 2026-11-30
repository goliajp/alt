//! A repository is shown at the path of its name, so none is created under a
//! name the instance answers at for itself.
use super::*;
use alt_server_store::RESERVED_REPOSITORY_NAMES;

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn no_repository_is_created_under_a_name_the_instance_answers_at() {
    let mut f = Fixture::new();
    for name in RESERVED_REPOSITORY_NAMES {
        let refused = f.store.create_repository(&f.credential, name, 1000);
        assert!(
            matches!(
                refused,
                Err(alt_server_store::Error::Precondition(
                    "repository name is reserved"
                ))
            ),
            "{name}"
        );
    }
    let held: i64 = (f.client())
        .query_one(
            "SELECT count(*) FROM alt_repositories WHERE id = ANY($1)",
            &[&RESERVED_REPOSITORY_NAMES.to_vec()],
        )
        .unwrap()
        .get(0);
    assert_eq!(held, 0);
    // a name that only holds a reserved one is a name like any other
    for name in ["repos-of-mine", "web2", "my-settings"] {
        f.store
            .create_repository(&f.credential, name, 1000)
            .unwrap();
    }
}

/// Names a repository may well have, which no name kept for a page takes.
const ORDINARY: [&str; 7] = [
    "alt", "atlas", "ledger", "courier", "orchard", "harbor", "lantern",
];

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_repository_that_has_a_name_kept_after_it_was_created_is_found() {
    let mut f = Fixture::new();
    assert_eq!(RESERVED_REPOSITORY_NAMES.len(), 32);
    for name in ORDINARY {
        assert!(!RESERVED_REPOSITORY_NAMES.contains(&name), "{name}");
        f.store
            .create_repository(&f.credential, name, 1000)
            .unwrap();
    }
    assert_eq!(
        f.store.repositories_under_reserved_names().unwrap(),
        [""; 0]
    );
    // as an earlier version made them, before these names were kept
    for name in ["status", "login"] {
        let made = "INSERT INTO alt_repositories(id,recovery_epoch,object_format,quota_bytes) VALUES($1,1,'sha1',1000)";
        f.client().execute(made, &[&name]).unwrap();
    }
    assert_eq!(
        f.store.repositories_under_reserved_names().unwrap(),
        ["login", "status"]
    );
}
