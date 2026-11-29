//! Requests a server refuses for want of credentials, and addresses whose
//! user or password alt refuses to take.

use std::fs;
use std::path::Path;

use super::{Helper, failed, repo_with_origin, server_repo};
use crate::push::ok;
use crate::wire_test_server::spawn_guarded;

/// A remote written into the repository at `root` as a hand would write it:
/// `alt remote add` takes no address it would refuse to send to.
fn written(root: &Path, name: &str, url: &str) {
    let body = format!("url={url}\nfetch=+refs/heads/*:refs/remotes/{name}/*\n");
    fs::write(root.join(".alt/remotes").join(name), body).unwrap();
}

#[test]
fn a_refusal_for_want_of_credentials_tells_how_to_give_them() {
    let (server, _) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "alice", "tok-alice");
    let helper = Helper::at("elsewhere.example");
    let url = format!("http://{host}");
    let repo = repo_with_origin(&helper, &url);
    let root = repo.path();
    let added = helper.alt(root, &["remote", "add", "alt-golia", &url], &[]);
    ok("remote add", added);
    fs::write(root.join("a.txt"), "hello\n").unwrap();
    ok("alt add", helper.alt(root, &["add", "."], &[]));
    ok(
        "alt commit",
        helper.alt(root, &["commit", "-m", "first"], &[]),
    );

    let ways = "set ALT_HTTP_USER_ALT_GOLIA and ALT_HTTP_TOKEN_ALT_GOLIA";
    for command in ["fetch", "push"] {
        let said = failed(helper.alt(root, &[command, "alt-golia"], &[]));
        assert!(said.contains("http 401: Authentication required"), "{said}");
        let hint = "hint: the request was sent without credentials; for the credentials of \
                    remote 'alt-golia', give them to a git credential helper";
        assert!(said.contains(hint), "{said}");
        assert!(said.contains(ways), "{said}");
    }
    // with the helpers off, none is pointed at
    let off = [("ALT_NO_CREDENTIAL_HELPER", "1")];
    let said = failed(helper.alt(root, &["fetch", "alt-golia"], &off));
    assert!(
        said.contains(&format!("remote 'alt-golia', {ways}")),
        "{said}"
    );
    for (_, sent_as) in guard.seen() {
        assert_eq!(sent_as, None);
    }

    // a user nothing gives a password for, with a character a terminal acts on
    written(root, "named", &format!("http://no%1Bbody@{host}"));
    let said = failed(helper.alt(root, &["fetch", "named"], &[]));
    let hint = "hint: no password was found for user 'no%1Bbody', and the request was sent \
                as that user with an empty password";
    assert!(said.contains(hint), "{said}");
    assert!(!said.contains('\u{1b}'), "{said:?}");
    let sent = guard.seen().pop().unwrap().1;
    assert_eq!(sent.as_deref(), Some("no\u{1b}body:"));
}

/// A line break in the user of an address would be a line of its own in what
/// the helper is asked, and name another host to it: the helper here knows
/// `alice` at `other.example`, and the address is of this server.
#[test]
fn a_user_with_a_line_break_is_asked_of_no_helper_and_sent_nowhere() {
    let (server, _) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "alice", "tok-alice");
    let helper = Helper::at("other.example");
    let repo = repo_with_origin(&helper, &format!("http://{host}"));
    let root = repo.path();
    for (n, escape) in ["%0a", "%0D", "%00"].into_iter().enumerate() {
        let url = format!("http://alice{escape}host=other.example@{host}");
        let name = format!("r{n}");
        let added = failed(helper.alt(root, &["remote", "add", &name, &url], &[]));
        assert!(
            added.contains("with a line break or a NUL in it"),
            "{added}"
        );
        assert!(!root.join(".alt/remotes").join(&name).exists());
        let cloned = failed(helper.alt(root, &["clone", &url, &name], &[]));
        assert!(
            cloned.contains("with a line break or a NUL in it"),
            "{cloned}"
        );
        assert!(!root.join(&name).exists());

        written(root, &name, &url);
        for command in ["fetch", "push"] {
            let said = failed(helper.alt(root, &[command, &name], &[]));
            let why = format!(
                "the address of remote '{name}' names a user or a password with a line break"
            );
            assert!(said.contains(&why), "{said}");
        }
    }
    assert_eq!(helper.asked(), "");
    assert_eq!(guard.seen(), []);
}

/// A `/`, `?` or `#` in a password ends the host for every reader of the
/// address, Git too, and the rest of the password stands in the path: such
/// an address is refused, and shown up to where the password starts.
#[test]
fn a_password_that_ends_the_host_is_refused_and_no_part_of_it_shown() {
    let (server, _) = server_repo();
    let (host, guard) = spawn_guarded(server.path().to_owned(), "alice", "zq/xk7");
    let helper = Helper::at(&host);
    let repo = repo_with_origin(&helper, &format!("http://{host}"));
    let root = repo.path();
    let mut all = String::new();
    for (n, password) in ["zq/xk7", "zq?xk7", "zq#xk7", "zq%ffxk7"]
        .into_iter()
        .enumerate()
    {
        let url = format!("http://alice:{password}@{host}/r");
        let name = format!("r{n}");
        all += &failed(helper.alt(root, &["remote", "add", &name, &url], &[]));
        assert!(!root.join(".alt/remotes").join(&name).exists());
        all += &failed(helper.alt(root, &["clone", &url], &[]));
        written(root, &name, &url);
        all += &failed(helper.alt(root, &["fetch", &name], &[]));
    }
    assert_eq!(
        all.matches("that no port number follows").count(),
        9,
        "{all}"
    );
    assert_eq!(
        all.matches("is not UTF-8 once its %-escapes").count(),
        3,
        "{all}"
    );
    let list = ok("remote list", helper.alt(root, &["remote", "list"], &[]));
    let json = ok(
        "list --json",
        helper.alt(root, &["remote", "list", "--json"], &[]),
    );
    assert!(list.contains("r0\thttp://alice:***\n"), "{list}");
    assert!(
        list.contains(&format!("r3\thttp://alice@{host}/r\n")),
        "{list}"
    );
    let fetch = [
        "complete",
        "--shell",
        "zsh",
        "--current",
        "2",
        "--",
        "alt",
        "fetch",
        "r",
    ];
    let offered = ok("complete", helper.alt(root, &fetch, &[]));
    assert!(offered.contains("r1\thttp://alice:***\n"), "{offered}");
    for shown in [&all, &list, &json, &offered] {
        assert!(!shown.contains("xk7") && !shown.contains("zq"), "{shown}");
    }
    assert_eq!(helper.asked(), "");
    assert_eq!(guard.seen(), []);
}
