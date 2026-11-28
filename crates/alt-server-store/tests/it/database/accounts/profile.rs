//! What an account shows of itself to whoever is signed in.
use super::own::{proved, session};
use super::*;
use alt_server_store::Error;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_is_shown_by_its_names_and_the_address_it_chose_and_a_name_it_gave_up_leads_to_it() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    made(&mut f, "eve");
    for address in ["private@example.com", "shown@example.com"] {
        (f.store)
            .add_account_email(OPERATOR, "alice", address, true)
            .unwrap();
    }
    let by = session(&mut f, "eve");
    let shown = |f: &mut Fixture, reference: &str| f.store.profile(&by, reference).unwrap();
    let told = shown(&mut f, "alice").unwrap();
    assert_eq!(
        (
            told.id.as_str(),
            told.login_name.as_str(),
            told.kind.as_str()
        ),
        (alice.id.as_str(), "alice", "human")
    );
    assert_eq!(
        (
            told.display_name.as_str(),
            &told.public_email,
            told.disabled
        ),
        ("A Person", &None, false)
    );
    (f.store)
        .set_public_email(OPERATOR, "alice", Some("shown@example.com"))
        .unwrap();
    let told = shown(&mut f, &alice.id).unwrap();
    assert_eq!(told.public_email.as_deref(), Some("shown@example.com"));

    // she takes another name: the one she gave up leads to her, under the name she has now
    let own = session(&mut f, "alice");
    proved(&mut f, &own, PASSWORD);
    (f.store)
        .set_own_login_name(&own, &origin(), "alice-renamed")
        .unwrap();
    for name in ["alice", "alice-renamed"] {
        assert_eq!(shown(&mut f, name).unwrap().login_name, "alice-renamed");
    }
    // nobody by a name or an id is nobody, and what is no name is refused
    assert_eq!(shown(&mut f, "nobody-here"), None);
    assert_eq!(shown(&mut f, &format!("acct_{}", "0".repeat(32))), None);
    assert!(refused(f.store.profile(&by, "Alice")).starts_with("login name: "));
    assert!(refused(f.store.profile(&by, "private@example.com")).starts_with("login name: "));

    // disabled, she is shown by her names and without the address she showed
    (f.store)
        .set_account_state(OPERATOR, "alice-renamed", AccountState::Disabled)
        .unwrap();
    let told = shown(&mut f, "alice").unwrap();
    assert_eq!((told.disabled, told.public_email), (true, None));
    // whoever is not signed in to anything is shown nothing
    assert!(matches!(
        f.store.profile(&own, "eve"),
        Err(Error::Unauthorized)
    ));
}
