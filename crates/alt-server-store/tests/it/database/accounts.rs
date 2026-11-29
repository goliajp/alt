//! Accounts: the tables hold what they are to hold, an instance of the schema
//! before them is upgraded, and an account is made, changed, read and signed in
//! to as it is meant to be.
use super::*;
use alt_browser_auth::PublicOrigin;
use alt_server_store::{Account, AccountKind, AccountState, Authority, NewAccount};

mod address_rows;
mod at_once;
mod at_once_limits;
mod attempts;
mod attributed;
mod attributed_again;
mod constraints;
mod digest_keys;
mod emails;
mod fact_tables;
mod kept_out;
mod listed;
mod lost_key;
mod made;
mod made_of_actor;
mod name_facts_at_once;
mod names;
mod no_change;
mod one_text;
mod own;
mod own_emails;
mod own_limits;
mod own_secrets;
mod profile;
mod reads_only;
pub(super) mod schema_25;
mod schema_25_isolation;
mod schema_25_names;
mod schema_25_rows;
mod sessions;
mod sign_in;
mod states;
mod told_by;
mod under;
mod unverified;
mod waiting;
mod withheld;

const PASSWORD: &str = "a password of an account under test";
const OPERATOR: Authority<'static> = Authority::Operator;

fn origin() -> PublicOrigin {
    PublicOrigin::parse("https://alt.example.test").unwrap()
}
/// a person's account as the operator asks for one, with [`PASSWORD`]
fn person(login: &str) -> NewAccount<'_> {
    NewAccount {
        kind: AccountKind::Human,
        login_name: login,
        display_name: "A Person",
        administrator: false,
        parent: None,
        password: Some(PASSWORD),
        reserved_name: false,
        principal: None,
    }
}
/// An administrator account of the actor `actor`, which is also its login name:
/// what tokens and grants were issued to that actor is the account's.
pub(super) fn of_actor(f: &mut Fixture, actor: &str, password: &str) -> Account {
    let new = NewAccount {
        display_name: actor,
        administrator: true,
        password: Some(password),
        reserved_name: true,
        principal: Some(actor),
        ..person(actor)
    };
    f.store.create_account(OPERATOR, &new).unwrap()
}
fn made(f: &mut Fixture, login: &str) -> Account {
    f.store.create_account(OPERATOR, &person(login)).unwrap()
}
/// what a refusal of the store says it is for
fn refused<T>(done: alt_server_store::Result<T>) -> &'static str {
    match done {
        Err(alt_server_store::Error::Precondition(why)) => why,
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("was not refused"),
    }
}
fn texts(f: &Fixture, sql: &str) -> Vec<String> {
    let rows = f.client().query(sql, &[]).unwrap();
    rows.iter().map(|row| row.get(0)).collect()
}
/// The events of an account in the order they happened, with who did each: an
/// account or an actor without one by its name, anyone else by what it is.
fn events(f: &Fixture, account: &str) -> Vec<String> {
    let rows = f.client().query(
        "SELECT event||' by '||COALESCE(actor,actor_kind) FROM alt_account_events WHERE account=$1 ORDER BY sequence",
        &[&account],
    );
    rows.unwrap().iter().map(|row| row.get(0)).collect()
}
/// the session a sign-in as `login` with `password` opens, where it opens one
fn signed_in(
    f: &mut Fixture,
    login: &str,
    password: &str,
) -> Option<alt_server_store::BrowserLogin> {
    let address = "127.0.0.1".parse().unwrap();
    (f.store)
        .browser_login(&origin(), login, password, address, 3_600_000)
        .unwrap()
}
