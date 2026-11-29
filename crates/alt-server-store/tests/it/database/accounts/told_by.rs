//! Who a fact says did it, and the one name no token and no account goes by.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_fact_tells_an_account_an_actor_without_one_and_the_operator_apart() {
    let mut f = Fixture::new();
    let first = made(&mut f, "first");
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
    // no fact holds a login name: an account is in the facts by its id
    let facts = texts(
        &f,
        "SELECT e::text FROM alt_account_events e UNION ALL SELECT details::text FROM alt_instance_audit WHERE action LIKE 'account.%'",
    );
    let names = ["first", "third", "fourth", "fifth"];
    assert!(
        (facts.iter()).all(|line| names.iter().all(|name| !line.contains(name))),
        "{facts:?}"
    );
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
