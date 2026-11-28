//! What is issued to nobody: a recovery token to an account that cannot act, a
//! token to an agent account, a login name that was an actor's, and the first
//! token of an instance to a text that is somebody else's name.
use super::*;

fn attributed(kind: ActorKind) -> Attribution {
    Attribution {
        kind,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    }
}
fn revoked(f: &Fixture, actor: &str) -> Vec<String> {
    let rows = f.client().query(
        "SELECT revoked::text FROM alt_credentials WHERE actor_id=$1 ORDER BY 1",
        &[&actor],
    );
    rows.unwrap().iter().map(|row| row.get(0)).collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_that_cannot_act_is_given_no_recovery_token_and_keeps_what_it_has() {
    let mut f = Fixture::new();
    let administrator = |login| NewAccount {
        administrator: true,
        ..person(login)
    };
    let alice = (f.store)
        .create_account(OPERATOR, &administrator("alice"))
        .unwrap();
    (f.store)
        .create_account(OPERATOR, &administrator("carol"))
        .unwrap();
    let human = attributed(ActorKind::Human);
    (f.store)
        .issue_local_token(&f.credential, "alice", &human, future(), true)
        .unwrap();
    let recovery = format!("alt1_{}", "ab".repeat(32));
    let recover = |f: &mut Fixture| {
        (f.store).recover_local_token("alice", &recovery, future() - 60_000, "the token is lost")
    };
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::ReadOnly)
        .unwrap();
    let refusal = refused(recover(&mut f));
    assert!(
        refusal.starts_with("this account is read-only or disabled")
            && refusal.contains("recover-local-administrator"),
        "{refusal}"
    );
    // the token she had is not revoked for a recovery that did not happen
    assert_eq!(revoked(&f, &alice.id), ["false"]);
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::Disabled)
        .unwrap();
    assert!(refused(recover(&mut f)).starts_with("this account is read-only or disabled"));
    assert_eq!(revoked(&f, &alice.id), ["true"]);

    // made active again, she is recovered: the token is issued and administers
    (f.store)
        .recover_local_administrator("alice", "another password of alice", "locked out")
        .unwrap();
    recover(&mut f).unwrap();
    let recovered = f.store.authenticate(&recovery).unwrap();
    let by = Authority::Administrator(&recovered);
    assert_eq!(f.store.accounts(by, "", 10).unwrap().len(), 2);
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_agent_account_is_issued_no_token_that_would_say_a_person_acts() {
    let mut f = Fixture::new();
    made(&mut f, "alice");
    let helper = NewAccount {
        kind: AccountKind::Agent,
        parent: Some("alice"),
        password: None,
        ..person("helper")
    };
    let helper = f.store.create_account(OPERATOR, &helper).unwrap();
    let why = "an agent account is issued no token: the account it stands under delegates to it";
    let secret = format!("alt1_{}", "cd".repeat(32));
    for kind in [ActorKind::Human, ActorKind::Service] {
        for written in ["helper", helper.id.as_str()] {
            let by = attributed(kind);
            let issued = (f.store).issue_local_token(&f.credential, written, &by, future(), false);
            assert_eq!(refused(issued), why);
            let known = (f.store).issue_local_token_with_secret(
                &f.credential,
                &secret,
                written,
                &by,
                future(),
                false,
            );
            assert_eq!(refused(known), why);
        }
    }
    assert_eq!(revoked(&f, &helper.id), [""; 0]);
    // the person it stands under is issued one as before
    (f.store)
        .issue_local_token(
            &f.credential,
            "alice",
            &attributed(ActorKind::Human),
            future(),
            false,
        )
        .unwrap();
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_text_tokens_were_issued_to_is_no_login_name_once_its_credentials_are_removed() {
    let mut f = Fixture::new();
    (f.store)
        .issue_local_token(
            &f.credential,
            "ci",
            &attributed(ActorKind::Service),
            future(),
            false,
        )
        .unwrap();
    // what the removal of ended credentials leaves of the actor: nothing in that table
    (f.client())
        .batch_execute("DELETE FROM alt_credentials WHERE actor_id='ci'")
        .unwrap();
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &person("ci"))),
        "login name is what another actor goes by: its tokens and grants are not this account's"
    );
    // it is still the actor it was: a grant to the text is a grant to it
    (f.store)
        .set_grants(&f.credential, "repository", "ci", true, false, &[])
        .unwrap();
    assert_eq!(
        texts(&f, "SELECT actor_id FROM alt_issued_actors ORDER BY 1"),
        ["ci", "owner"]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_first_token_of_an_instance_goes_to_no_text_that_names_somebody_else() {
    let mut f = Fixture::new();
    made(&mut f, "alice");
    // an instance whose credentials all ended and were removed is bootstrapped anew
    (f.client())
        .batch_execute("DELETE FROM alt_credentials")
        .unwrap();
    let secret = format!("alt1_{}", "ef".repeat(32));
    let unknown = format!("acct_{}", "0".repeat(32));
    let agent = NewAccount {
        kind: AccountKind::Agent,
        parent: Some("alice"),
        password: None,
        ..person("alice-agent")
    };
    let agent = f.store.create_account(OPERATOR, &agent).unwrap();
    for (actor, why) in [
        (
            agent.actor_id.as_str(),
            "an agent account is issued no token: the account it stands under delegates to it",
        ),
        (
            "alice",
            "this text is the login name of an account: no other actor goes by it",
        ),
        (unknown.as_str(), "unknown account"),
        (
            "local-operator",
            "this actor name is the operator's: no token and no account goes by it",
        ),
    ] {
        assert_eq!(refused(f.store.bootstrap_admin(actor, future())), why);
        let known = f.store.bootstrap_admin_with_token(actor, future(), &secret);
        assert_eq!(refused(known), why);
    }
    assert_eq!(
        texts(&f, "SELECT count(*)::text FROM alt_credentials"),
        ["0"]
    );
    // the actor it was bootstrapped with before is one it may be bootstrapped with again
    (f.store)
        .bootstrap_admin_with_token("owner", future(), &secret)
        .unwrap();
}
