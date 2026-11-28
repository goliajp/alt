//! The accounts the tests of the browser sign in to.
use super::*;
use alt_server_store::{AccountState, Authority};

/// an account of a person made by the administrator of the fixture, its login
/// name also its display name
pub(super) fn user(f: &mut Fixture, login: &str, administrator: bool) {
    f.store
        .create_local_user(&f.credential, login, login, PASSWORD, administrator)
        .unwrap();
}

/// An administrator account of the actor `actor`, which is also its login name:
/// the requests it makes in the browser are that actor's.
pub(super) fn administrator_of_actor(f: &mut Fixture, actor: &str) {
    let new = alt_server_store::NewAccount {
        kind: alt_server_store::AccountKind::Human,
        login_name: actor,
        display_name: actor,
        administrator: true,
        parent: None,
        password: Some(PASSWORD),
        reserved_name: false,
        principal: Some(actor),
    };
    f.store.create_account(Authority::Operator, &new).unwrap();
}
/// disables the account of `login`, beside another administrator that can act
pub(super) fn disabled(f: &mut Fixture, login: &str) {
    user(f, "another-administrator", true);
    let by = Authority::Operator;
    (f.store.set_account_state(by, login, AccountState::Disabled)).unwrap();
}
