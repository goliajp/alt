//! A push of an account that only reads is refused before its body is looked at.

use super::*;
use alt_server_store::{AccountKind, AccountState, Authority, NewAccount};

/// the account of a person and a token of it
fn account(f: &mut Fixture, login: &str) -> String {
    let new = NewAccount {
        kind: AccountKind::Human,
        login_name: login,
        display_name: login,
        administrator: false,
        parent: None,
        password: None,
        reserved_name: false,
        principal: None,
    };
    f.store.create_account(Authority::Operator, &new).unwrap();
    let human = Attribution {
        kind: ActorKind::Human,
        on_behalf_of: None,
        delegation_id: None,
        agent_session: None,
    };
    (f.store)
        .issue_local_token(&f.credential, login, &human, future(), false)
        .unwrap()
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by server acceptance and closing gate"]
fn a_push_of_an_account_that_only_reads_is_refused_before_its_body_is_looked_at() {
    let mut f = Fixture::new();
    let writer = account(&mut f, "writer");
    let reader = account(&mut f, "reader");
    let admin = f.credential.clone();
    (f.store)
        .set_grants(&admin, "repository", "writer", true, true, &grants())
        .unwrap();
    (f.store)
        .set_grants(&admin, "repository", "reader", true, false, &[])
        .unwrap();
    let server = Running::start(&f);
    let url = format!("{}/git/repository", server.url);
    // What is no push at all. Whoever may push is told so of the body; whoever
    // may not is refused without it.
    let body = b"neither commands nor a pack";
    let told = |token: &str| receive(&url, token, body).0;
    let (looked_at, refused) = (told(&writer), told(&reader));
    assert_ne!(looked_at, refused);

    let state = |f: &mut Fixture, state: AccountState| {
        (f.store)
            .set_account_state(Authority::Operator, "writer", state)
            .unwrap();
    };
    state(&mut f, AccountState::ReadOnly);
    assert_eq!(told(&writer), refused);
    // it still reads the repository
    let directory = alt_os::temp::tempdir().unwrap();
    ok(directory.path(), &writer, &["ls-remote", &url]);
    state(&mut f, AccountState::Active);
    assert_eq!(told(&writer), looked_at);
}
