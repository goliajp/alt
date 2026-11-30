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

/// A repository is listed with whether the branch it holds as its default is
/// there: a page says nothing of a branch a repository has not.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_repository_is_listed_with_whether_it_has_its_default_branch() {
    let mut f = Fixture::new();
    let (store, admin) = (&mut f.store, &f.credential);
    store
        .create_repository(admin, "other", 100_000_000)
        .unwrap();
    (store.set_grants(admin, "other", "owner", true, true, &grants())).unwrap();
    let listed = |f: &mut Fixture| {
        let page = f.store.workbench_repositories(&f.credential, "", 20);
        let has = |r: &alt_server_store::WorkbenchRepository| {
            let branch = r.default_branch.clone();
            (
                r.scope.repository_instance_id.clone(),
                branch,
                r.default_branch_exists,
            )
        };
        page.unwrap().items.iter().map(has).collect::<Vec<_>>()
    };
    let main = || "refs/heads/main".to_owned();
    let both = |first: bool, second: bool| {
        [
            ("other".to_owned(), main(), first),
            ("repository".to_owned(), main(), second),
        ]
    };
    // neither has a ref
    assert_eq!(listed(&mut f), both(false, false));
    let oid = "1".repeat(40);
    let put = |f: &Fixture, repository: &str, name: &str| {
        let insert = "INSERT INTO alt_refs(repository,name,oid) VALUES($1,$2,$3)";
        let row = [&repository.to_owned(), &name.to_owned(), &oid];
        (f.client().execute(insert, &[row[0], row[1], row[2]])).unwrap();
    };
    // a branch that is not the default one, a tag of its name, and the
    // default branch of another repository are not it
    put(&f, "other", "refs/heads/develop");
    put(&f, "other", "refs/tags/main");
    put(&f, "repository", "refs/heads/main");
    assert_eq!(listed(&mut f), both(false, true));
    put(&f, "other", "refs/heads/main");
    assert_eq!(listed(&mut f), both(true, true));
}
