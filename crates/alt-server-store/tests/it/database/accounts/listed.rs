//! Who lists and reads accounts.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn accounts_are_listed_and_read_by_the_operator_and_by_administrators_only() {
    let mut f = Fixture::new();
    let first = made(&mut f, "first");
    let second = made(&mut f, "second");
    let mut ids = [first.id.clone(), second.id.clone()];
    ids.sort();
    let listed = f.store.accounts(OPERATOR, "", 100).unwrap();
    assert_eq!(listed.iter().map(|a| a.id.clone()).collect::<Vec<_>>(), ids);
    let page = f.store.accounts(OPERATOR, &ids[0], 1).unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].id, ids[1]);
    assert!(
        f.store.accounts(OPERATOR, "", 0).is_err() && f.store.accounts(OPERATOR, "", 101).is_err()
    );
    let by_name = f.store.account(OPERATOR, "first", false).unwrap();
    let by_id = f.store.account(OPERATOR, &first.id, false).unwrap();
    assert_eq!(by_name.account.id, by_id.account.id);
    assert_eq!(
        refused(f.store.account(OPERATOR, "third", false)),
        "unknown account"
    );
    // whoever is no administrator reads no account, its own included
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let session = signed_in(&mut f, "first", PASSWORD).unwrap();
    let credential = f.store.authenticate(&session.token).unwrap();
    let by = Authority::Administrator(&credential);
    assert!(matches!(
        f.store.accounts(by, "", 10),
        Err(alt_server_store::Error::Unauthorized)
    ));
    assert!(matches!(
        f.store.account(by, "first", true),
        Err(alt_server_store::Error::Unauthorized)
    ));
    assert!(matches!(
        f.store.create_account(by, &person("third")),
        Err(alt_server_store::Error::Unauthorized)
    ));
    let by = Authority::Administrator(&f.credential);
    assert_eq!(f.store.accounts(by, "", 10).unwrap().len(), 2);
    let by_admin = f.store.create_account(by, &person("third")).unwrap();
    // an administrator without an account is named by what its token goes by
    assert_eq!(events(&f, &by_admin.id), ["account.created by owner"]);
}
