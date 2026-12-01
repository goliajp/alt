//! A remote that answers with a redirect to another host: the
//! credentials kept for the remote are sent to the host of its address,
//! and never to the one it sends the request on to.

use std::path::Path;
use std::process::Output;
use std::sync::{Arc, Mutex};

use super::{Helper, failed, repo_with_origin, server_repo};
use crate::wire_test_server::spawn_guarded;

const OF_ORIGIN: [(&str, &str); 3] = [
    ("ALT_HTTP_USER_ORIGIN", "alice"),
    ("ALT_HTTP_TOKEN_ORIGIN", "tok-alice"),
    ("ALT_NO_CREDENTIAL_HELPER", "1"),
];

type Sent = Arc<Mutex<Vec<Option<String>>>>;

/// A server that sends every request on to the same path at `to`;
/// returns its `host:port` and the `Authorization` of each request.
fn sending_on(to: &str) -> (String, Sent) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let host = server.server_addr().to_string();
    let sent = Sent::default();
    let (to, kept) = (to.to_owned(), sent.clone());
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let mut sent = req.headers().iter();
            let found = sent.find(|h| h.field.equiv("Authorization"));
            let found = found.map(|h| h.value.as_str().to_owned());
            kept.lock().unwrap().push(found);
            let on = format!("Location: http://{to}{}", req.url());
            let on: tiny_http::Header = on.parse().unwrap();
            let _ = req.respond(tiny_http::Response::empty(302).with_header(on));
        }
    });
    (host, sent)
}

/// Runs `command` against a remote that sends every request on to
/// another host, which lets nobody in: the first is sent the credentials
/// of the remote, the other none, and the command fails without a word
/// of the password.
fn kept_from_the_other(command: impl FnOnce(&Helper, &str) -> Output) {
    let (theirs, _) = server_repo();
    let (other, guard) = spawn_guarded(theirs.path().to_owned(), "mallory", "tok-m");
    let (host, sent) = sending_on(&other);
    let helper = Helper::at(&host);
    let said = failed(command(&helper, &host));
    assert!(!said.contains("tok-alice"), "{said}");
    let ours = alt_base64::STANDARD.encode("alice:tok-alice");
    let sent = sent.lock().unwrap();
    assert!(sent.contains(&Some(format!("Basic {ours}"))), "{sent:?}");
    let seen = guard.seen();
    assert!(!seen.is_empty(), "{said}");
    for (named, sent_as) in &seen {
        assert_eq!(*named, other);
        assert_eq!(*sent_as, None, "{seen:?}");
    }
}

fn of_origin(command: &'static [&'static str]) {
    kept_from_the_other(|helper, host| {
        let repo = repo_with_origin(helper, &format!("http://{host}/x"));
        helper.alt(repo.path(), command, &OF_ORIGIN)
    });
}

#[test]
fn a_listing_sent_on_to_another_host_takes_no_credentials_there() {
    of_origin(&["ls-remote", "origin"]);
}

#[test]
fn a_fetch_sent_on_to_another_host_takes_no_credentials_there() {
    of_origin(&["fetch", "origin"]);
}

#[test]
fn a_clone_sent_on_to_another_host_takes_no_credentials_there() {
    kept_from_the_other(|helper, host| {
        let dir = alt_os::temp::tempdir().unwrap();
        let address = format!("http://{host}/x");
        helper.alt(dir.path(), &["clone", &address, "cloned"], &OF_ORIGIN)
    });
}

fn commit(helper: &Helper, root: &Path) {
    std::fs::write(root.join("a.txt"), "hello\n").unwrap();
    crate::push::ok("alt add", helper.alt(root, &["add", "."], &[]));
    let committed = helper.alt(root, &["commit", "-m", "first"], &[]);
    crate::push::ok("alt commit", committed);
}

#[test]
fn a_push_sent_on_to_another_host_takes_no_credentials_there() {
    kept_from_the_other(|helper, host| {
        let repo = repo_with_origin(helper, &format!("http://{host}/x"));
        commit(helper, repo.path());
        helper.alt(repo.path(), &["push", "origin"], &OF_ORIGIN)
    });
}

#[test]
fn an_lfs_fetch_sent_on_to_another_host_takes_no_credentials_there() {
    kept_from_the_other(|helper, host| {
        let (from, to) = (
            alt_os::temp::tempdir().unwrap(),
            alt_os::temp::tempdir().unwrap(),
        );
        crate::lfs::git_lfs_repo(from.path());
        std::fs::remove_dir_all(from.path().join(".git/lfs")).unwrap();
        let into = to.path().display().to_string();
        crate::lfs::ok(helper.alt(from.path(), &["import", &into], &[]));
        let address = format!("http://{host}/team/repo");
        let added = helper.alt(to.path(), &["remote", "add", "origin", &address], &[]);
        crate::lfs::ok(added);
        helper.alt(to.path(), &["lfs", "fetch"], &OF_ORIGIN)
    });
}
