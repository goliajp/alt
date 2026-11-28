//! Making accounts and reading them.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_has_an_id_of_its_own_and_goes_by_it() {
    let mut f = Fixture::new();
    let first = made(&mut f, "example-user");
    let second = made(&mut f, "second");
    for account in [&first, &second] {
        assert!(account.id.starts_with("acct_") && account.id.len() == 37);
        assert_eq!(account.actor_id, account.id);
        assert_eq!(
            (account.kind.as_str(), account.state.as_str()),
            ("human", "active")
        );
        assert!(account.password_login && !account.administrator);
        assert_eq!(account.public_email, None);
    }
    assert_ne!(first.id, second.id);
    assert_eq!(first.login_name, "example-user");
    assert_eq!(events(&f, &first.id), ["account.created by operator"]);
    // what is issued to the login name or to the id is issued to the account
    let token = |f: &mut Fixture, to: &str| {
        let human = Attribution {
            kind: ActorKind::Human,
            on_behalf_of: None,
            delegation_id: None,
            agent_session: None,
        };
        let token = (f
            .store
            .issue_local_token(&f.credential, to, &human, future(), false))
        .unwrap();
        let credential = f.store.authenticate(&token).unwrap();
        f.store.principal(&credential).unwrap().actor_id
    };
    assert_eq!(token(&mut f, "example-user"), first.id);
    assert_eq!(token(&mut f, &first.id), first.id);
    assert_eq!(token(&mut f, "nobody-of-that-name"), "nobody-of-that-name");
    (f.store.set_grants(
        &f.credential,
        "repository",
        "example-user",
        true,
        false,
        &[],
    ))
    .unwrap();
    (f.store
        .set_review_grant(&f.credential, "repository", "example-user", true))
    .unwrap();
    let granted = texts(
        &f,
        "SELECT actor_id FROM alt_grants WHERE repository='repository' AND actor_id<>'owner' UNION ALL SELECT actor_id FROM alt_review_grants",
    );
    assert_eq!(granted, [first.id.clone(), first.id.clone()]);
    // The instance audit and the facts name no person and hold no password,
    // and the facts no login name either: an account is in them by its id.
    let written = texts(
        &f,
        "SELECT details::text FROM alt_instance_audit UNION ALL SELECT details::text FROM alt_account_events",
    );
    assert!(
        written
            .iter()
            .all(|line| !line.contains("A Person") && !line.contains(PASSWORD))
    );
    let facts = texts(
        &f,
        "SELECT e::text FROM alt_account_events e UNION ALL SELECT details::text FROM alt_instance_audit WHERE action LIKE 'account.%'",
    );
    assert!(
        facts
            .iter()
            .all(|line| !line.contains("example-user") && !line.contains("second")),
        "{facts:?}"
    );
    // a fact tells an account, an actor without one and the operator apart
    let third = f
        .store
        .create_account(Authority::Administrator(&f.credential), &person("third"))
        .unwrap();
    let administrator = NewAccount {
        administrator: true,
        ..person("fourth")
    };
    let fourth = f.store.create_account(OPERATOR, &administrator).unwrap();
    let human = Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    };
    let issued = (f.store)
        .issue_local_token(&f.credential, &fourth.id, &human, future(), true)
        .unwrap();
    let credential = f.store.authenticate(&issued).unwrap();
    let fifth = f
        .store
        .create_account(Authority::Administrator(&credential), &person("fifth"))
        .unwrap();
    let by = |f: &Fixture, account: &str| {
        let row = f.client().query_one(
            "SELECT actor_kind,actor FROM alt_account_events WHERE account=$1 AND event='account.created'",
            &[&account],
        );
        let row = row.unwrap();
        (row.get::<_, String>(0), row.get::<_, Option<String>>(1))
    };
    assert_eq!(by(&f, &first.id), ("operator".into(), None));
    assert_eq!(
        by(&f, &third.id),
        ("principal".into(), Some("owner".into()))
    );
    assert_eq!(by(&f, &fifth.id), ("account".into(), Some(fourth.id)));
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn no_token_and_no_account_goes_by_the_name_the_audit_keeps_for_the_operator() {
    let mut f = Fixture::new();
    let human = Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    };
    let refusal = "this actor name is the operator's: no token and no account goes by it";
    for administrator in [false, true] {
        let issued = (f.store).issue_local_token(
            &f.credential,
            "local-operator",
            &human,
            future(),
            administrator,
        );
        assert_eq!(refused(issued), refusal);
    }
    let token = format!("alt1_{}", "5".repeat(64));
    let known = (f.store).issue_local_token_with_secret(
        &f.credential,
        &token,
        "local-operator",
        &human,
        future(),
        true,
    );
    assert_eq!(refused(known), refusal);
    let of_the_operator = NewAccount {
        reserved_name: true,
        principal: Some("local-operator"),
        ..person("local-operator")
    };
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &of_the_operator)),
        refusal
    );
    assert_eq!(
        texts(
            &f,
            "SELECT count(*)::text FROM alt_credentials WHERE actor_id='local-operator'"
        ),
        ["0"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_login_name_follows_the_rule_is_not_a_reserved_one_and_is_given_once() {
    let mut f = Fixture::new();
    for name in [
        "Alice",
        "do_ra",
        "do.ra",
        "-alice",
        "alice-",
        "",
        "a@example.com",
    ] {
        let refusal = refused(f.store.create_account(OPERATOR, &person(name)));
        assert!(refusal.starts_with("login name: "), "{name}: {refusal}");
    }
    for name in ["admin", "owner", "root", "explore", "search", "share", "v2"] {
        assert_eq!(
            refused(f.store.create_account(OPERATOR, &person(name))),
            "login name is reserved"
        );
        // an administrator in the browser is not the operator, whatever it asks
        let asked = NewAccount {
            reserved_name: true,
            ..person(name)
        };
        let by = Authority::Administrator(&f.credential);
        assert_eq!(
            refused(f.store.create_account(by, &asked)),
            "login name is reserved"
        );
    }
    let owner = NewAccount {
        reserved_name: true,
        ..person("owner")
    };
    assert_eq!(
        f.store.create_account(OPERATOR, &owner).unwrap().login_name,
        "owner"
    );
    let alice = made(&mut f, "alice");
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &person("alice"))),
        "login name is taken"
    );
    // a name its holder gave up is still not free
    (f.client())
        .batch_execute("UPDATE alt_names SET retired_at=1 WHERE name='alice'")
        .unwrap();
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &person("alice"))),
        "login name is taken"
    );
    assert_eq!(texts(&f, "SELECT count(*)::text FROM alt_accounts"), ["2"]);
    assert_eq!(
        texts(&f, "SELECT account FROM alt_names WHERE name='alice'"),
        [alice.id]
    );
    let short = NewAccount {
        password: Some("short"),
        ..person("weak")
    };
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &short)),
        "password policy"
    );
    let unnamed = NewAccount {
        display_name: " ",
        ..person("unnamed")
    };
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &unnamed)),
        "display name"
    );
    // none of the refusals left a part of an account behind
    assert_eq!(
        texts(
            &f,
            "SELECT (SELECT count(*) FROM alt_accounts)::text||' '||(SELECT count(*) FROM alt_names)||' '||(SELECT count(*) FROM alt_account_profiles)||' '||(SELECT count(*) FROM alt_account_passwords)"
        ),
        ["2 2 2 2"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_is_of_a_kind_and_only_an_agent_stands_under_a_person() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let service = NewAccount {
        kind: AccountKind::Service,
        password: None,
        ..person("backup")
    };
    let service = f.store.create_account(OPERATOR, &service).unwrap();
    assert_eq!(
        (service.kind.as_str(), service.password_login),
        ("service", false)
    );
    let agent = |parent: Option<&'static str>| NewAccount {
        kind: AccountKind::Agent,
        parent,
        password: None,
        ..person("helper")
    };
    assert!(refused(f.store.create_account(OPERATOR, &agent(None))).contains("name its parent"));
    assert!(
        refused(f.store.create_account(OPERATOR, &agent(Some("backup")))).contains("of a person")
    );
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &agent(Some("nobody")))),
        "unknown account"
    );
    let with_password = NewAccount {
        password: Some(PASSWORD),
        ..agent(Some("alice"))
    };
    assert!(refused(f.store.create_account(OPERATOR, &with_password)).contains("no password"));
    let administrator = NewAccount {
        administrator: true,
        ..agent(Some("alice"))
    };
    assert!(refused(f.store.create_account(OPERATOR, &administrator)).contains("no administrator"));
    let helper = f
        .store
        .create_account(OPERATOR, &agent(Some("alice")))
        .unwrap();
    assert_eq!(
        (helper.kind.as_str(), helper.parent.as_deref()),
        ("agent", Some(alice.id.as_str()))
    );
    let under = NewAccount {
        parent: Some("alice"),
        ..person("under")
    };
    assert!(refused(f.store.create_account(OPERATOR, &under)).contains("only an agent"));
    let managed = NewAccount {
        kind: AccountKind::Managed,
        ..person("managed")
    };
    assert!(refused(f.store.create_account(OPERATOR, &managed)).contains("organization"));

    // a person's account becomes a service's and back; one that agents stand
    // under stays a person's, and none becomes managed or stops being it
    assert!(
        refused(
            f.store
                .set_account_kind(OPERATOR, "alice", AccountKind::Service, None)
        )
        .contains("stand under")
    );
    assert!(
        refused(
            f.store
                .set_account_kind(OPERATOR, "alice", AccountKind::Managed, None)
        )
        .contains("managed")
    );
    assert!(
        refused(
            f.store
                .set_account_kind(OPERATOR, "backup", AccountKind::Agent, None)
        )
        .contains("name its parent")
    );
    assert!(
        refused(
            f.store
                .set_account_kind(OPERATOR, "backup", AccountKind::Human, Some("alice"))
        )
        .contains("only an agent")
    );
    let person = f
        .store
        .set_account_kind(OPERATOR, "backup", AccountKind::Human, None)
        .unwrap();
    assert_eq!(person.kind, "human");
    let agent =
        (f.store
            .set_account_kind(OPERATOR, &person.id, AccountKind::Agent, Some(&alice.id)))
        .unwrap();
    assert_eq!(
        (agent.kind.as_str(), agent.parent.as_deref()),
        ("agent", Some(alice.id.as_str()))
    );
    assert!(
        refused(
            f.store
                .set_account_kind(OPERATOR, "backup", AccountKind::Agent, Some("backup"))
        )
        .contains("of a person")
    );
    let freed = f
        .store
        .set_account_kind(OPERATOR, "helper", AccountKind::Service, None)
        .unwrap();
    assert_eq!((freed.kind.as_str(), freed.parent), ("service", None));
    assert_eq!(
        events(&f, &service.id),
        [
            "account.created by operator",
            "account.kind_changed by operator",
            "account.kind_changed by operator",
        ]
    );
    // nor is an agent's account given one afterwards
    let given = f
        .store
        .reset_local_password(&f.credential, "backup", PASSWORD);
    assert_eq!(refused(given), "an agent account has no password");
    // an account with a password does not become an agent's
    assert!(
        refused(
            f.store
                .set_account_kind(OPERATOR, "alice", AccountKind::Agent, Some("alice"))
        )
        .contains("no password")
    );
}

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
