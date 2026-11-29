//! The settings pages in a real browser, against the service and its database.
use super::*;
use alt_server_store::{AccountKind, Authority, NewAccount};

const PASSWORD: &str = "a private browser acceptance password";

fn account(store: &mut Store, login: &str, administrator: bool) {
    let new = NewAccount {
        kind: AccountKind::Human,
        login_name: login,
        display_name: login,
        administrator,
        parent: None,
        password: Some(PASSWORD),
        reserved_name: false,
        principal: None,
    };
    store.create_account(Authority::Operator, &new).unwrap();
}

/// Runs where `ALT_WORKBENCH_SETTINGS` names the browser script and
/// `ALT_WORKBENCH_ASSETS` the built workbench; without them there is no browser
/// to drive, and nothing is checked.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP, the built workbench and a Playwright Chromium"]
fn an_account_manages_itself_on_the_settings_pages_of_a_real_browser() {
    let Some(script) = std::env::var_os("ALT_WORKBENCH_SETTINGS") else {
        return;
    };
    let mut server = Server::new();
    server.store.email_keys(Some(server::email_keys()));
    for (login, administrator) in [("ada", false), ("mallory", false), ("chief", true)] {
        account(&mut server.store, login, administrator);
    }
    for address in ["first@example.com", "second@example.com"] {
        let by = Authority::Operator;
        (server.store.add_account_email(by, "ada", address, true)).unwrap();
    }
    let state = alt_os::temp::tempdir().unwrap();
    let stage = |stage: &str| {
        let result = Command::new("node")
            .arg(&script)
            .env("ALT_BROWSER_ORIGIN", &server.url)
            .env("ALT_SETTINGS_STAGE", stage)
            .env("ALT_SETTINGS_STATE", state.path().join("ada.json"))
            .status()
            .unwrap();
        assert!(result.success(), "settings acceptance failed at {stage}");
    };
    stage("fresh");
    // the session the browser keeps proved to be its account longer ago than counts
    server.aged_sessions();
    stage("aged");
}
