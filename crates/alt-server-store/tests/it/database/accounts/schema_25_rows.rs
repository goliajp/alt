//! The upgrade to schema 25 with what an instance had: accounts with tokens and
//! grants, a failure half way, and an instance of a schema long before.
use super::schema_25::*;
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn accounts_with_tokens_and_grants_and_login_names_the_rule_does_not_take_are_upgraded() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    // an account as the browser made them: an actor of its own, and a login name apart from it
    let token = (f
        .store
        .issue_local_token(&f.credential, "user-1", &human(), future(), false))
    .unwrap();
    (f.store
        .set_grants(&f.credential, "repository", "user-1", true, false, &[]))
    .unwrap();
    let bob = NewAccount {
        principal: Some("user-1"),
        ..person("bob")
    };
    f.store.create_account(OPERATOR, &bob).unwrap();
    let session = signed_in(&mut f, "bob", PASSWORD).unwrap();
    as_schema_24(&f);
    let hash = texts(
        &f,
        "SELECT password_hash FROM alt_web_accounts WHERE actor_id='user-1'",
    )
    .remove(0);
    let earlier = format!(
        "UPDATE alt_web_accounts SET login_name='bob.smith',generation=7 WHERE actor_id='user-1';
         UPDATE alt_web_sessions SET account_generation=7;
         INSERT INTO alt_web_accounts VALUES('user-2','bob-smith','Bob Two','{hash}',true,false,1),('user-3','eve@example.com','Eve','{hash}',false,true,4),('user_4','._.','Odd','{hash}',false,false,1),('user-5','{}','Long','{hash}',false,false,1)",
        "x".repeat(128)
    );
    f.client().batch_execute(&earlier).unwrap();
    migrated(&mut f, 24);

    let accounts = texts(
        &f,
        "SELECT a.actor_id||' '||n.name||' '||p.display_name||' '||a.kind||' '||a.state||' '||a.administrator||' '||a.generation||' '||(e.details->>'renamed') FROM alt_accounts a JOIN alt_names n ON n.account=a.id JOIN alt_account_profiles p ON p.account=a.id JOIN alt_account_events e ON e.account=a.id ORDER BY 1",
    );
    assert_eq!(
        accounts,
        [
            "user-1 bob-smith-2 A Person human active false 7 true".to_owned(),
            "user-2 bob-smith Bob Two human active true 1 false".to_owned(),
            "user-3 eve-example-com Eve human disabled false 4 true".to_owned(),
            format!("user-5 {} Long human active false 1 true", "x".repeat(39)),
            "user_4 unnamed Odd human active false 1 true".to_owned(),
        ]
    );
    assert_eq!(
        texts(
            &f,
            "SELECT count(*)::text FROM alt_account_passwords WHERE hash LIKE '$argon2id$%'"
        ),
        ["5"]
    );
    let ids = texts(&f, "SELECT id FROM alt_accounts");
    assert!(
        ids.iter()
            .all(|id| id.starts_with("acct_") && id.len() == 37)
    );
    // the token and the grants of the actor are the account's, and so is its session
    let credential = f.store.authenticate(&token).unwrap();
    assert_eq!(f.store.principal(&credential).unwrap().actor_id, "user-1");
    assert!(f.store.repository_info(&credential, "repository").is_ok());
    let open = f.store.authenticate(&session.token).unwrap();
    let user = f.store.browser_session(&open, &origin()).unwrap().user;
    assert_eq!(
        (
            user.actor_id.as_str(),
            user.login_name.as_str(),
            user.generation
        ),
        ("user-1", "bob-smith-2", 7)
    );
    // each signs in by the name it has now; the disabled one does not
    assert!(signed_in(&mut f, "bob.smith", PASSWORD).is_none());
    assert!(signed_in(&mut f, "bob-smith-2", PASSWORD).is_some());
    assert_eq!(
        signed_in(&mut f, "bob-smith", PASSWORD)
            .unwrap()
            .user
            .actor_id,
        "user-2"
    );
    assert!(signed_in(&mut f, "eve-example-com", PASSWORD).is_none());
    assert!(signed_in(&mut f, "unnamed", PASSWORD).is_some());
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_upgrade_that_fails_leaves_the_instance_as_it_was_and_is_then_done_again() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    of_actor(&mut f, "owner", PASSWORD);
    made(&mut f, "second");
    signed_in(&mut f, "owner", PASSWORD).unwrap();
    as_schema_24(&f);
    // a row no account can be made of: the upgrade stops at it
    (f.client())
        .batch_execute("UPDATE alt_web_accounts SET display_name='' WHERE login_name='second'")
        .unwrap();
    let before = (
        layout_24(&f),
        rows(&f, "alt_web_accounts"),
        rows(&f, "alt_web_sessions"),
        rows(&f, "alt_schema"),
        rows(&f, "alt_instance"),
    );
    assert!(super::super::schema_20::migrate(&mut f, 24).is_err());
    let after = (
        layout_24(&f),
        rows(&f, "alt_web_accounts"),
        rows(&f, "alt_web_sessions"),
        rows(&f, "alt_schema"),
        rows(&f, "alt_instance"),
    );
    assert_eq!(after, before);
    (f.client())
        .batch_execute(
            "UPDATE alt_web_accounts SET display_name='Second' WHERE login_name='second'",
        )
        .unwrap();
    migrated(&mut f, 24);
    assert_eq!(
        texts(&f, "SELECT n.name FROM alt_names n ORDER BY 1"),
        ["owner", "second"]
    );
    assert_eq!(
        texts(
            &f,
            "SELECT max(version)::text||' '||count(*) FROM alt_schema"
        ),
        ["25 25"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_instance_of_schema_21_is_upgraded_all_the_way_with_its_accounts() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    of_actor(&mut f, "owner", PASSWORD);
    Payload::new("before-the-upgrade", None).publish_new(&mut f.store, &f.credential);
    let session = signed_in(&mut f, "owner", PASSWORD).unwrap();
    super::super::schema_22::as_schema_21(&f);
    assert_eq!(
        texts(&f, "SELECT max(version)::text FROM alt_schema"),
        ["21"]
    );
    assert_eq!(rows(&f, "alt_web_accounts").len(), 1);
    migrated(&mut f, 21);
    assert_eq!(
        texts(
            &f,
            "SELECT max(version)::text||' '||count(*) FROM alt_schema"
        ),
        ["25 25"]
    );
    let owner = f.store.account(OPERATOR, "owner", false).unwrap().account;
    assert_eq!(owner.actor_id, "owner");
    assert_eq!(
        f.store
            .repository_info(&f.credential, "repository")
            .unwrap()
            .refs
            .len(),
        1
    );
    let credential = f.store.authenticate(&session.token).unwrap();
    assert_eq!(
        f.store
            .browser_session(&credential, &origin())
            .unwrap()
            .user
            .id,
        owner.id
    );
}
