//! Who commits are by and what an account shows of itself, in a real browser,
//! against the service and its database.
use super::*;
use alt_server_store::{AccountKind, AccountState, Authority, NewAccount};

const PASSWORD: &str = "a private browser acceptance password";

fn account(store: &mut Store, login: &str, display_name: &str, administrator: bool) {
    let new = NewAccount {
        kind: AccountKind::Human,
        login_name: login,
        display_name,
        administrator,
        parent: None,
        password: Some(PASSWORD),
        reserved_name: false,
        principal: None,
    };
    store.create_account(Authority::Operator, &new).unwrap();
}

/// Runs where `ALT_WORKBENCH_PEOPLE` names the browser script and
/// `ALT_WORKBENCH_ASSETS` the built workbench; without them there is no browser
/// to drive, and nothing is checked.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP, real Git, the built workbench and a Playwright Chromium"]
fn commits_are_shown_by_the_accounts_they_count_as_in_a_real_browser() {
    let Some(script) = std::env::var_os("ALT_WORKBENCH_PEOPLE") else {
        return;
    };
    let mut server = Server::new();
    server.store.email_keys(Some(server::email_keys()));
    let by = Authority::Operator;
    for (login, name, administrator) in [
        ("ada", "Ada of Example", false),
        ("mallory", "mallory", false),
        ("gone", "gone", false),
        ("chief", "chief", true),
    ] {
        account(&mut server.store, login, name, administrator);
        (server.store)
            .set_grants(&server.admin, "repository", login, true, false, &[])
            .unwrap();
    }
    for address in ["private@example.com", "shown@example.com"] {
        (server.store.add_account_email(by, "ada", address, true)).unwrap();
    }
    (server
        .store
        .set_public_email(by, "ada", Some("shown@example.com")))
    .unwrap();
    (server
        .store
        .add_account_email(by, "gone", "gone@example.com", true))
    .unwrap();
    (server
        .store
        .set_public_email(by, "gone", Some("gone@example.com")))
    .unwrap();
    (server
        .store
        .set_account_state(by, "gone", AccountState::Disabled))
    .unwrap();

    let temp = alt_os::temp::tempdir().unwrap();
    let work = temp.path();
    git(
        work,
        &server.token,
        &["init", "-q", "--initial-branch=main"],
    );
    // The first commit is signed a day from now with her private address, and
    // one below is signed with it now: both count as hers while the address
    // counts, and as nobody's while she has it not count, which the browser
    // has her switch.
    let tree = String::from_utf8(git(work, &server.token, &["write-tree"])).unwrap();
    let later = future() / 1000 + 86_400;
    let first = format!(
        "tree {}\nauthor Ada Later <private@example.com> {later} +0000\ncommitter Ada Later <private@example.com> {later} +0000\n\nlater\n",
        tree.trim()
    );
    std::fs::write(work.join(".first"), first).unwrap();
    let written = ["hash-object", "-t", "commit", "-w", ".first"];
    let first = String::from_utf8(git(work, &server.token, &written)).unwrap();
    std::fs::remove_file(work.join(".first")).unwrap();
    let based = ["update-ref", "refs/heads/main", first.trim()];
    git(work, &server.token, &based);
    for (file, name, email) in [
        ("hers", "Ada Private", "private@example.com"),
        ("strangers", "A Stranger", "stranger@example.com"),
    ] {
        std::fs::write(work.join(file), file).unwrap();
        git(work, &server.token, &["add", "."]);
        let (name, email) = (format!("user.name={name}"), format!("user.email={email}"));
        git(
            work,
            &server.token,
            &["-c", &name, "-c", &email, "commit", "-qm", file],
        );
    }
    let url = format!("{}/git/repository", server.url);
    git(work, &server.token, &["push", "-q", &url, "main"]);

    let result = Command::new("node")
        .arg(&script)
        .env("ALT_BROWSER_ORIGIN", &server.url)
        .status()
        .unwrap();
    assert!(result.success(), "people acceptance failed");
}
