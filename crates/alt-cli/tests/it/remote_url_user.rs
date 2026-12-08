//! A remote address with a `user@` or a `user:password@` before its host,
//! against a server that lets one user in: who the credential helper is asked
//! for, who the requests are sent as and to which host, and that a password
//! in an address is shown nowhere.

use std::fs;

use crate::push::{empty_server_repo, git, ok};
use crate::wire_test_server::spawn_guarded;

mod addressed;
mod helper;
mod redirected;
mod refused;
use helper::nowhere;
pub(crate) use helper::{Helper, failed};

/// A git repository with one commit on `main`; returns it and the commit.
pub(super) fn server_repo() -> (alt_os::temp::TempDir, String) {
    let dir = alt_os::temp::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main", "."]);
    git(repo, &["config", "user.email", "srv@example.com"]);
    git(repo, &["config", "user.name", "Server"]);
    fs::write(repo.join("readme.md"), "hello\n").unwrap();
    git(repo, &["add", "."]);
    git(repo, &["commit", "-q", "-m", "first"]);
    let main = git(repo, &["rev-parse", "refs/heads/main"]);
    (dir, main.trim().to_owned())
}

/// An alt repository with `origin` at `url`.
pub(super) fn repo_with_origin(helper: &Helper, url: &str) -> alt_os::temp::TempDir {
    let dir = alt_os::temp::tempdir().unwrap();
    ok("alt init", helper.alt(dir.path(), &["init", "."], &[]));
    let added = helper.alt(dir.path(), &["remote", "add", "origin", url], &[]);
    ok("alt remote add", added);
    dir
}

#[test]
fn a_fetch_asks_the_helper_for_the_user_of_the_address_at_its_host() {
    let (server, main) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "alice", "tok-alice");
    let helper = Helper::at(&host);
    let repo = repo_with_origin(&helper, &format!("http://alice@{host}"));

    let fetched = helper.alt(repo.path(), &["fetch", "origin", "--json"], &[]);
    let fetched = ok("alt fetch", fetched);
    assert!(fetched.contains(&main), "{fetched}");
    let asked = helper.asked();
    assert!(asked.contains(&format!("host={host}\n")), "{asked}");
    assert!(asked.contains("username=alice\n"), "{asked}");
    assert!(!asked.contains('@'), "{asked}");
    // as Git does: the user alone first, a helper once that is refused
    let seen = guard.seen();
    assert_eq!(seen[0], (host.clone(), Some("alice:".to_owned())));
    assert!(seen.len() > 1);
    for (named, sent_as) in &seen[1..] {
        assert_eq!(*named, host);
        assert_eq!(sent_as.as_deref(), Some("alice:tok-alice"));
    }
}

#[test]
fn a_push_asks_the_helper_for_the_user_of_the_address_at_its_host() {
    let server = empty_server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "alice", "tok-alice");
    let helper = Helper::at(&host);
    let repo = repo_with_origin(&helper, &format!("http://alice@{host}"));
    let root = repo.path();
    fs::write(root.join("a.txt"), "hello\n").unwrap();
    ok("alt add", helper.alt(root, &["add", "."], &[]));
    ok(
        "alt commit",
        helper.alt(root, &["commit", "-m", "first"], &[]),
    );

    let pushed = ok(
        "alt push",
        helper.alt(root, &["push", "origin", "--json"], &[]),
    );
    assert!(pushed.contains("\"status\":\"ok\""), "{pushed}");
    let log = helper.alt(root, &["log", "--pretty=oneline", "-n", "1"], &[]);
    let log = ok("alt log", log);
    let tip = log.split_whitespace().next().unwrap();
    let main = git(server.path(), &["rev-parse", "refs/heads/main"]);
    assert_eq!(main.trim(), tip);

    let asked = helper.asked();
    assert!(asked.contains(&format!("host={host}\n")), "{asked}");
    assert!(asked.contains("username=alice\n"), "{asked}");
    let seen = guard.seen();
    assert_eq!(seen[0], (host.clone(), Some("alice:".to_owned())));
    for (named, sent_as) in &seen[1..] {
        assert_eq!(*named, host);
        assert_eq!(sent_as.as_deref(), Some("alice:tok-alice"));
    }
}

/// A token written as the user of an address is sent as Git sends it, with
/// an empty password, where nothing gives a password for it.
#[test]
fn a_user_no_password_is_found_for_is_sent_with_an_empty_password() {
    let (server, main) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "ghp_token", "");
    let helper = Helper::at(&host);
    let repo = repo_with_origin(&helper, &format!("http://ghp_token@{host}"));
    for env in [&[][..], &[("ALT_NO_CREDENTIAL_HELPER", "1")]] {
        let fetched = helper.alt(repo.path(), &["fetch", "origin", "--json"], env);
        assert!(ok("alt fetch", fetched).contains(&main));
    }
    // nobody is asked for a password the server does not want
    assert_eq!(helper.asked(), "");
    for (named, sent_as) in guard.seen() {
        assert_eq!(named, host);
        assert_eq!(sent_as.as_deref(), Some("ghp_token:"));
    }
}

/// A password a helper gives is sent once: refused as well, the command
/// ends there, and the helper is not asked again.
#[test]
fn a_refused_password_of_a_helper_ends_the_command_after_two_requests() {
    let (server, _) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "alice", "tok-alice");
    let helper = Helper::at(&host);
    let repo = repo_with_origin(&helper, &format!("http://wrong@{host}"));

    let said = failed(helper.alt(repo.path(), &["fetch", "origin"], &[]));
    assert!(said.contains("http 401: Authentication required"), "{said}");
    let hint = "hint: the request was sent as user 'wrong'; for the credentials of remote 'origin'";
    assert!(said.contains(hint), "{said}");
    let asked = helper.asked();
    assert_eq!(asked.matches("username=wrong\n").count(), 1, "{asked}");
    let sent = |as_: &str| (host.clone(), Some(as_.to_owned()));
    assert_eq!(guard.seen(), [sent("wrong:"), sent("wrong:tok-wrong")]);
}

/// A helper asked for the user of the address may answer with another: the
/// requests after the refused one are sent as the user it gave.
#[test]
fn the_user_a_helper_gives_is_taken_over_the_user_of_the_address() {
    let (server, main) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "bob", "tok-bob");
    let helper = Helper::at(&host);
    let repo = repo_with_origin(&helper, &format!("http://shared@{host}"));

    let fetched = helper.said(repo.path(), &["fetch", "origin", "--json"]);
    assert!(fetched.contains(&main), "{fetched}");
    let asked = helper.asked();
    assert_eq!(asked.matches("username=shared\n").count(), 1, "{asked}");
    let seen = guard.seen();
    assert_eq!(seen[0], (host.clone(), Some("shared:".to_owned())));
    assert!(seen.len() > 1);
    for (named, sent_as) in &seen[1..] {
        assert_eq!(*named, host);
        assert_eq!(sent_as.as_deref(), Some("bob:tok-bob"));
    }
}

/// Git sends the user and the password of an address as they are, decoded,
/// and asks no helper. The address is stored as given, so a later fetch goes
/// out the same way, and is shown without the password.
#[test]
fn a_clone_uses_the_password_of_the_address_and_shows_it_nowhere() {
    let (server, main) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "carol", "p@ss:w");
    let helper = Helper::at(&host);
    let url = format!("http://carol:p%40ss%3Aw@{host}");
    let parent = alt_os::temp::tempdir().unwrap();

    let out = helper.alt(parent.path(), &["clone", &url], &[]);
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let said = format!("{}{err}", ok("alt clone", out));
    let clone = parent.path().join(&host);
    assert!(clone.join("readme.md").is_file(), "{said}");
    let head = helper.alt(&clone, &["log", "--pretty=oneline", "-n", "1"], &[]);
    assert!(ok("alt log", head).starts_with(&main));

    assert_eq!(helper.asked(), "");
    for (named, sent_as) in guard.seen() {
        assert_eq!(named, host);
        assert_eq!(sent_as.as_deref(), Some("carol:p@ss:w"));
    }

    let stored = fs::read_to_string(clone.join(".alt/remotes/origin")).unwrap();
    assert!(stored.contains(&format!("url={url}\n")), "{stored}");
    ok("alt fetch", helper.alt(&clone, &["fetch", "origin"], &[]));

    let list = helper.said(&clone, &["remote", "list"]);
    assert_eq!(list, format!("origin\thttp://carol@{host}\n"));
    let json = helper.said(&clone, &["remote", "list", "--json"]);
    assert!(json.contains(&format!("http://carol@{host}")), "{json}");
    let added = helper.said(&clone, &["remote", "add", "again", &url]);
    let offered = helper.offered(&clone, "o");
    let origin = format!("origin\thttp://carol@{host}\n");
    assert!(offered.contains(&origin), "{offered}");
    let again = helper.said(parent.path(), &["clone", &url, "again", "--json"]);
    let shown = format!("\"url\":\"http://carol@{host}\"");
    assert!(again.contains(&shown), "{again}");
    nowhere(
        &["p%40ss", "p@ss"],
        &[&said, &json, &added, &offered, &again],
    );
}

#[test]
fn a_refused_password_of_the_address_is_in_no_error() {
    let (server, _) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "alice", "tok-alice");
    let helper = Helper::at(&host);
    let repo = repo_with_origin(&helper, &format!("http://alice:wrong-pw@{host}"));

    let said = failed(helper.alt(repo.path(), &["fetch", "origin"], &[]));
    assert!(said.contains("http 401: Authentication required"), "{said}");
    assert!(said.contains("sent as user 'alice'"), "{said}");
    assert!(!said.contains("wrong-pw"), "{said}");
    // as with Git, the helper is not asked for another password
    assert_eq!(helper.asked(), "");
    assert_eq!(
        guard.seen(),
        [(host.clone(), Some("alice:wrong-pw".to_owned()))]
    );

    // nothing listens at port 1
    let dead = "http://alice:wrong-pw@127.0.0.1:1/x.git";
    let added = helper.alt(repo.path(), &["remote", "add", "dead", dead], &[]);
    ok("remote add", added);
    let said = failed(helper.alt(repo.path(), &["fetch", "dead"], &[]));
    assert!(said.contains("127.0.0.1"), "{said}");
    assert!(!said.contains("wrong-pw"), "{said}");
}

/// `ALT_HTTP_USER_<NAME>` with `ALT_HTTP_TOKEN_<NAME>` is who a request is
/// sent as, whoever the address names and whatever the helper knows.
#[test]
fn the_environment_is_taken_over_the_user_of_the_address() {
    let (server, main) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "dave", "tok-dave");
    let helper = Helper::at(&host);
    let env = [
        ("ALT_HTTP_USER_ORIGIN", "dave"),
        ("ALT_HTTP_TOKEN_ORIGIN", "tok-dave"),
    ];
    for user in ["alice@", "alice:in-the-address@"] {
        let repo = repo_with_origin(&helper, &format!("http://{user}{host}"));
        let fetched = helper.alt(repo.path(), &["fetch", "origin", "--json"], &env);
        assert!(ok("alt fetch", fetched).contains(&main));
    }
    assert_eq!(helper.asked(), "");
    for (named, sent_as) in guard.seen() {
        assert_eq!(named, host);
        assert_eq!(sent_as.as_deref(), Some("dave:tok-dave"));
    }
}
