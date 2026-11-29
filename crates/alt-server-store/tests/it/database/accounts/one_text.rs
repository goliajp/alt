//! One text names one identity: a login name is no text another actor goes by,
//! and a text that is two of them all the same is refused until whoever wrote
//! it says which was meant.
use super::*;

const OTHER_ACTOR: &str =
    "login name is what another actor goes by: its tokens and grants are not this account's";
const A_LOGIN_NAME: &str = "this text is the login name of an account: no other actor goes by it";

fn human() -> Attribution {
    Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    }
}
/// whom the grants of the repository are issued to, but for the owner
fn granted(f: &Fixture) -> Vec<String> {
    texts(
        f,
        "SELECT actor_id FROM alt_grants WHERE actor_id<>'owner' ORDER BY 1",
    )
}
fn grant(f: &mut Fixture, to: &str) -> alt_server_store::Result<()> {
    (f.store).set_grants(&f.credential, "repository", to, true, false, &[])
}
fn ambiguous<T>(done: alt_server_store::Result<T>) -> String {
    match done {
        Err(alt_server_store::Error::Ambiguous(told)) => told,
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("was not refused"),
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_login_name_is_no_text_another_actor_goes_by() {
    let mut f = Fixture::new();
    // an actor without an account, with a token and a grant
    (f.store)
        .issue_local_token(&f.credential, "ci", &human(), future(), false)
        .unwrap();
    grant(&mut f, "ci").unwrap();
    (f.store)
        .set_review_grant(&f.credential, "repository", "reviews", true)
        .unwrap();
    for by in [OPERATOR, Authority::Administrator(&f.credential.clone())] {
        for name in ["ci", "reviews"] {
            assert_eq!(
                refused(f.store.create_account(by, &person(name))),
                OTHER_ACTOR
            );
        }
    }
    // the operator makes the account of that actor: the name is then its own
    let of_ci = NewAccount {
        principal: Some("ci"),
        ..person("ci")
    };
    let ci = f.store.create_account(OPERATOR, &of_ci).unwrap();
    assert_eq!((ci.actor_id.as_str(), ci.login_name.as_str()), ("ci", "ci"));
    // what an account is called on the protocol is nobody else's login name
    let of_user = NewAccount {
        principal: Some("user-1"),
        ..person("bob")
    };
    f.store.create_account(OPERATOR, &of_user).unwrap();
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &person("user-1"))),
        OTHER_ACTOR
    );
    // no account is made of an actor that is the login name of another
    let alice = made(&mut f, "alice");
    let of_alice = NewAccount {
        principal: Some("alice"),
        ..person("carol")
    };
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &of_alice)),
        "this actor is the login name of another account"
    );
    // and no token or grant is issued to an actor without an account by that
    // text, also once the name was given up
    let issue = |f: &mut Fixture, to: &str| {
        (f.store).issue_local_token(&f.credential, to, &human(), future(), false)
    };
    assert_eq!(refused(issue(&mut f, "principal:alice")), A_LOGIN_NAME);
    assert_eq!(refused(grant(&mut f, "principal:alice")), A_LOGIN_NAME);
    let renamed = format!(
        "UPDATE alt_names SET retired_at=1 WHERE name='alice'; INSERT INTO alt_names(name,account,claimed_at) VALUES('alice-now','{}',2)",
        alice.id
    );
    f.client().batch_execute(&renamed).unwrap();
    assert_eq!(refused(issue(&mut f, "alice")), A_LOGIN_NAME);
    assert_eq!(refused(grant(&mut f, "alice")), A_LOGIN_NAME);
    grant(&mut f, "alice-now").unwrap();
    // what begins like the id of an account and is none is no actor either
    let absent = format!("acct_{}", "0".repeat(32));
    for written in [
        absent.clone(),
        format!("principal:{absent}"),
        "id:alice-now".into(),
    ] {
        assert_eq!(refused(grant(&mut f, &written)), "unknown account");
        assert_eq!(refused(issue(&mut f, &written)), "unknown account");
    }
    assert_eq!(granted(&f), [alice.id.clone(), "ci".into()]);
    assert_eq!(texts(&f, "SELECT count(*)::text FROM alt_accounts"), ["3"]);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_text_that_is_two_identities_is_refused_with_both_until_it_is_said_which() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let bob = made(&mut f, "bob");
    let carol = made(&mut f, "carol");
    // What the rule keeps from coming about, written into the tables: bob is
    // called alice on the protocol, and grants were issued to an actor carol
    // that has no account.
    let crossed = format!(
        "UPDATE alt_accounts SET actor_id='alice' WHERE id='{}'; INSERT INTO alt_issued_actors VALUES('carol',1); INSERT INTO alt_grants(actor_id,repository,can_read,publish_records,grants) VALUES('carol','repository',true,false,'[]')",
        bob.id
    );
    f.client().batch_execute(&crossed).unwrap();
    let both = format!(
        "alice is the login name of account {} and the actor of account {}: write name:alice or principal:alice",
        alice.id, bob.id
    );
    let admin = f.credential.clone();
    assert_eq!(ambiguous(grant(&mut f, "alice")), both);
    let store = &mut f.store;
    assert_eq!(
        ambiguous(store.set_review_grant(&admin, "repository", "alice", true)),
        both
    );
    assert_eq!(
        ambiguous(store.issue_local_token(&admin, "alice", &human(), future(), false)),
        both
    );
    let token = format!("alt1_{}", "6".repeat(64));
    assert_eq!(
        ambiguous(store.recover_local_token("alice", &token, 1, "lost")),
        both
    );
    assert_eq!(ambiguous(store.account(OPERATOR, "alice", false)), both);
    assert_eq!(
        ambiguous(store.set_account_state(OPERATOR, "alice", AccountState::ReadOnly)),
        both
    );
    assert_eq!(
        ambiguous(grant(&mut f, "carol")),
        format!(
            "carol is the login name of account {} and an actor without an account that tokens or grants were issued to: write name:carol or principal:carol",
            carol.id
        )
    );
    assert_eq!(granted(&f), ["carol"]);

    // said which, each is the one it is
    grant(&mut f, "name:alice").unwrap();
    grant(&mut f, "principal:alice").unwrap();
    grant(&mut f, "name:carol").unwrap();
    grant(&mut f, "principal:carol").unwrap();
    let mut each = vec![
        alice.id.clone(),
        carol.id.clone(),
        "alice".to_owned(),
        "carol".to_owned(),
    ];
    each.sort();
    assert_eq!(granted(&f), each);
    grant(&mut f, &format!("id:{}", bob.id)).unwrap();
    grant(&mut f, &bob.id).unwrap();
    assert_eq!(granted(&f).len(), 4);
    let shown = |f: &mut Fixture, written: &str| {
        (f.store.account(OPERATOR, written, false).unwrap())
            .account
            .id
    };
    assert_eq!(shown(&mut f, "name:alice"), alice.id);
    assert_eq!(shown(&mut f, "principal:alice"), bob.id);
    assert_eq!(shown(&mut f, "bob"), bob.id);
    assert_eq!(shown(&mut f, &format!("id:{}", carol.id)), carol.id);
    // an actor without an account is no account
    assert_eq!(
        refused(f.store.account(OPERATOR, "principal:carol", false)),
        "unknown account"
    );
}
