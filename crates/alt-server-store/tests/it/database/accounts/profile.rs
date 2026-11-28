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
            told.login_name.as_deref(),
            told.kind.as_str()
        ),
        (alice.id.as_str(), Some("alice"), "human")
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
        let told = shown(&mut f, name).unwrap();
        assert_eq!(told.login_name.as_deref(), Some("alice-renamed"));
    }
    // nobody by a name or an id is nobody, and what is no name is refused
    assert_eq!(shown(&mut f, "nobody-here"), None);
    assert_eq!(shown(&mut f, &format!("acct_{}", "0".repeat(32))), None);
    assert!(refused(f.store.profile(&by, "Alice")).starts_with("login name: "));
    // what begins as an id and is none is refused as what is no name is
    for no_id in [
        "acct_x",
        "acct_",
        &format!("acct_{}", "0".repeat(31)),
        &alice.id.to_uppercase(),
    ] {
        let said = refused(f.store.profile(&by, no_id));
        assert!(
            said == "account id" || said.starts_with("login name: "),
            "{no_id}: {said}"
        );
    }
    assert_eq!(refused(f.store.profile(&by, "acct_x")), "account id");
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

/// An account that goes by no name any more, and shows none, as one that was
/// closed may be left: what it signed is still its own, its page is still
/// there by its id and by the name it had, and its credential is still told
/// what it shows.
#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_that_goes_by_no_name_any_more_is_found_and_shown_all_the_same() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    made(&mut f, "eve");
    (f.store)
        .add_account_email(OPERATOR, "alice", "a@example.com", true)
        .unwrap();
    let (own, by) = (session(&mut f, "alice"), session(&mut f, "eve"));
    let named = f.store.public_identity(&own).unwrap().unwrap();
    assert_eq!(named.login_name.as_deref(), Some("alice"));
    // the name she has is given up and none is taken, and what she shows is gone
    let left = format!(
        "UPDATE alt_names SET retired_at=1 WHERE account='{0}'; INSERT INTO alt_name_events(name,account,event,occurred_at,recorded_at) VALUES('alice','{0}','given_up',1,1); DELETE FROM alt_account_profiles WHERE account='{0}'",
        alice.id
    );
    f.client().batch_execute(&left).unwrap();
    let signed = [("a@example.com", 5)];
    let told = (f.store.attributed(&by, &signed).unwrap().remove(0)).account();
    let told = told.expect("what she signed is still hers");
    assert_eq!(
        (
            told.id.as_str(),
            &told.login_name,
            told.display_name.as_str()
        ),
        (alice.id.as_str(), &None, "")
    );
    for reference in [alice.id.as_str(), "alice"] {
        let shown = f.store.profile(&by, reference).unwrap().unwrap();
        assert_eq!(
            (shown.id.as_str(), &shown.login_name),
            (alice.id.as_str(), &None)
        );
    }
    let unnamed = f.store.public_identity(&own).unwrap().unwrap();
    assert_eq!((unnamed.login_name, unnamed.name.as_str()), (None, ""));
}
