//! `alt ls-remote <address>`: an address given as it is belongs to no
//! remote, and is sent the credentials kept for none.

use super::{Helper, failed, repo_with_origin, server_repo};
use crate::wire_test_server::spawn_guarded;

const OF_ORIGIN: [(&str, &str); 2] = [
    ("ALT_HTTP_USER_ORIGIN", "alice"),
    ("ALT_HTTP_TOKEN_ORIGIN", "tok-alice"),
];

#[test]
fn the_credentials_kept_for_a_remote_are_sent_to_no_other_address() {
    let (ours, main) = server_repo();
    let (theirs, _) = server_repo();
    let (host, guard) = spawn_guarded(ours.path().to_owned(), "alice", "tok-alice");
    let (other, other_guard) = spawn_guarded(theirs.path().to_owned(), "mallory", "tok-m");
    let helper = Helper::at(&host);
    let repo = repo_with_origin(&helper, &format!("http://{host}"));
    let no_helper = [
        OF_ORIGIN[0],
        OF_ORIGIN[1],
        ("ALT_NO_CREDENTIAL_HELPER", "1"),
    ];

    // by its name the remote is sent them
    let listed = helper.alt(repo.path(), &["ls-remote", "origin"], &no_helper);
    assert!(crate::push::ok("alt ls-remote", listed).contains(&main));
    let sent = Some("alice:tok-alice".to_owned());
    assert!(guard.seen().iter().all(|(_, sent_as)| *sent_as == sent));

    // another host, asked at its address, is sent nothing of them
    let address = format!("http://{other}");
    for env in [&OF_ORIGIN[..], &no_helper[..]] {
        let said = failed(helper.alt(repo.path(), &["ls-remote", &address], env));
        assert!(said.contains("http 401: Authentication required"), "{said}");
        assert!(
            said.contains("hint: the request was sent without credentials"),
            "{said}"
        );
        assert!(
            !said.contains("ORIGIN") && !said.contains("origin"),
            "{said}"
        );
    }
    let seen = other_guard.seen();
    assert!(!seen.is_empty());
    for (named, sent_as) in &seen {
        assert_eq!(*named, other);
        assert_eq!(*sent_as, None, "{seen:?}");
    }
    // the helper was asked of that host, with no user
    let asked = helper.asked();
    assert!(asked.contains(&format!("host={other}\n")), "{asked}");
    assert!(!asked.contains("username="), "{asked}");
}

#[test]
fn the_user_and_password_of_an_address_are_the_ones_it_is_asked_with() {
    let (server, main) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "carol", "tok-carol");
    let helper = Helper::at("elsewhere.invalid");
    let repo = repo_with_origin(&helper, "http://elsewhere.invalid/x");

    let address = format!("http://carol:tok-carol@{host}");
    let listed = helper.alt(repo.path(), &["ls-remote", &address], &OF_ORIGIN);
    assert!(crate::push::ok("alt ls-remote", listed).contains(&main));
    let seen = guard.seen();
    assert!(!seen.is_empty());
    for (named, sent_as) in &seen {
        assert_eq!(*named, host);
        assert_eq!(sent_as.as_deref(), Some("carol:tok-carol"), "{seen:?}");
    }
    assert_eq!(helper.asked(), "");
}
