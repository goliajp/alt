//! An agent account is no more than the account of the person it stands under.
use super::states::{begins, token};
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_agent_account_acts_as_far_as_the_person_it_stands_under_does() {
    let mut f = Fixture::new();
    made(&mut f, "alice");
    // an administrator beside alice: she may then stop being able to act
    let other = NewAccount {
        administrator: true,
        ..person("other")
    };
    f.store.create_account(OPERATOR, &other).unwrap();
    let helper = NewAccount {
        kind: AccountKind::Agent,
        parent: Some("alice"),
        password: None,
        ..person("helper")
    };
    let helper = f.store.create_account(OPERATOR, &helper).unwrap();
    (f.store)
        .set_grants(
            &f.credential,
            "repository",
            &helper.id,
            true,
            true,
            &grants(),
        )
        .unwrap();
    // No command issues a token to an agent account. It acts by what the
    // person delegates to it; here by a token that is made the agent's by hand.
    let (issued, credential) = token(&mut f, "stand-in", false);
    (f.client())
        .execute(
            "UPDATE alt_credentials SET actor_id=$1 WHERE actor_id='stand-in'",
            &[&helper.id],
        )
        .unwrap();
    let writes = |f: &mut Fixture| {
        f.store
            .pack_view(&credential, "repository")
            .map(|view| view.writable)
    };
    assert!(begins(&mut f, &credential, &helper.id, "while-active"));
    assert!(writes(&mut f).unwrap());

    // the person reads only: so does the agent, whose own state says nothing of it
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::ReadOnly)
        .unwrap();
    assert!(f.store.repository_info(&credential, "repository").is_ok());
    assert!(!begins(&mut f, &credential, &helper.id, "while-reading"));
    assert!(!writes(&mut f).unwrap());

    // the person is disabled: the token of the agent is refused wherever it is
    // shown, and is not revoked
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::Disabled)
        .unwrap();
    assert!(f.store.authenticate(&issued).is_err());
    assert!(f.store.repository_info(&credential, "repository").is_err());
    assert!(writes(&mut f).is_err());
    let all = alt_server_store::RefFilter::All;
    assert!(f.store.git_open(&issued, "repository", all).is_err());
    let own = format!(
        "SELECT a.state||' '||c.revoked FROM alt_accounts a JOIN alt_credentials c ON c.actor_id=a.actor_id WHERE a.id='{}'",
        helper.id
    );
    assert_eq!(texts(&f, &own), ["active false"]);
    // no agent is put under an account that cannot act
    let late = NewAccount {
        kind: AccountKind::Agent,
        parent: Some("alice"),
        password: None,
        ..person("late")
    };
    assert_eq!(
        refused(f.store.create_account(OPERATOR, &late)),
        "an agent account stands under an active account of a person"
    );

    // the person acts again, and so does the agent: nothing was done to it
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::Active)
        .unwrap();
    f.store.authenticate(&issued).unwrap();
    assert!(begins(&mut f, &credential, &helper.id, "active-again"));
    assert!(writes(&mut f).unwrap());
    assert_eq!(events(&f, &helper.id), ["account.created by operator"]);
}
