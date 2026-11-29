//! The account the operator makes of an actor that tokens and grants were issued to before.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_operator_makes_the_account_of_an_actor_that_has_tokens_already() {
    let mut f = Fixture::new();
    // the fixture's token and grants are of the actor `owner`, which has no account
    let by = Authority::Administrator(&f.credential);
    let asked = NewAccount {
        principal: Some("owner"),
        ..person("chief")
    };
    assert!(matches!(
        f.store.create_account(by, &asked),
        Err(alt_server_store::Error::Unauthorized)
    ));
    let chief = f.store.create_account(OPERATOR, &asked).unwrap();
    assert_eq!(chief.actor_id, "owner");
    assert!(chief.id.starts_with("acct_"));
    let again = NewAccount {
        principal: Some("owner"),
        ..person("other")
    };
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &again)),
        "actor already has an account"
    );
    let like_an_id = NewAccount {
        principal: Some("acct_mine"),
        ..person("other")
    };
    assert!(refused(f.store.create_account(OPERATOR, &like_an_id)).contains("account id"));
    // the session of the account is of the actor the grants were given to
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let session = signed_in(&mut f, "chief", PASSWORD).unwrap();
    assert_eq!(
        (session.user.id, session.user.actor_id.as_str()),
        (chief.id, "owner")
    );
    let credential = f.store.authenticate(&session.token).unwrap();
    assert!(f.store.repository_info(&credential, "repository").is_ok());
}
