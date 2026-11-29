//! A root of many repositories: what the server keeps open of them, and
//! what it does once it can open nothing more.

use std::fs;
use std::path::Path;

use crate::altd_server::{alt, ok, spawn_server_with_env};
use crate::altd_server_pack_limits::git;
use crate::altd_server_untrusted::repository;

#[cfg(target_os = "linux")]
mod room;

fn listed(url: &str) -> String {
    let patient = ["-c", "http.lowSpeedLimit=1", "-c", "http.lowSpeedTime=120"];
    let out = git(
        Path::new("."),
        &[&patient[..], &["ls-remote", url]].concat(),
    );
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The files the process has open. The sockets of its connections are not
/// among them: one that its peer has closed is closed when its thread comes
/// to it, which is whenever.
#[cfg(target_os = "linux")]
fn open_files(pid: u32) -> usize {
    let open = fs::read_dir(format!("/proc/{pid}/fd")).unwrap();
    let file = |entry: &fs::DirEntry| {
        // one closed between the listing and the look at it is no file
        let to = fs::read_link(entry.path());
        to.is_ok_and(|to| !to.to_string_lossy().starts_with("socket:"))
    };
    open.map(|entry| entry.unwrap()).filter(file).count()
}

/// Has the one worker of the server at `address` answer a request for a
/// repository that is not there. A request is answered before its worker
/// lets go of the repository it read: once the worker has answered this
/// one, it is done with the request before, and has no repository in hand.
#[cfg(target_os = "linux")]
fn worker_is_free(address: &str) {
    use std::io::{Read, Write};
    let mut socket = std::net::TcpStream::connect(address).unwrap();
    let absent = "GET /absent/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: h\r\nConnection: close\r\n\r\n";
    socket.write_all(absent.as_bytes()).unwrap();
    let mut answer = String::new();
    socket.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 4"), "{answer}");
}

/// Six repositories are asked for one after the other, and the server is
/// told to keep two open: it has no more files open after the sixth than
/// after the second, and one that was closed is opened again when it is
/// asked for.
#[cfg(target_os = "linux")]
#[test]
fn no_more_repositories_of_a_root_stay_open_than_the_server_is_told() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let root = tmp.path().join("root");
    let names = ["a", "b", "c", "d", "e", "f"];
    for name in names {
        repository(&root.join(name));
    }
    let server = spawn_server_with_env(&[
        ("ALT_SERVER_ROOT", root.to_str().unwrap()),
        ("ALT_SERVER_MAX_OPEN_REPOS", "2"),
        ("ALT_SERVER_WORKERS", "1"),
    ]);
    let mut open = Vec::new();
    for name in names {
        assert!(listed(&format!("http://{}/{name}/", server.addr)).contains("refs/heads/main"));
        worker_is_free(&server.addr);
        open.push(open_files(server.child.id()));
    }
    assert!(open[1] > open[0], "{open:?}");
    assert!(open[5] <= open[1], "{open:?}");
    assert!(listed(&format!("http://{}/a/", server.addr)).contains("refs/heads/main"));
}

/// A repository is removed and another is put under its name: what is
/// served from then on is the one that is there.
#[test]
fn a_repository_put_in_the_place_of_another_is_the_one_served() {
    put_in_place("ALT_SERVER_ROOT", "served/");
}

/// And so where the server serves the one repository it was started on.
#[test]
fn the_one_repository_of_a_server_put_in_the_place_of_another_is_the_one_served() {
    put_in_place("ALT_SERVER_REPO", "");
}

/// A server told of `root/served` through `told`, as a root or as its
/// repository, which it serves at `at`.
fn put_in_place(told: &str, at: &str) {
    let tmp = alt_os::temp::tempdir().unwrap();
    let root = tmp.path().join("root");
    repository(&root.join("served"));
    let serves = match at.is_empty() {
        true => root.join("served"),
        false => root.clone(),
    };
    let server = spawn_server_with_env(&[(told, serves.to_str().unwrap())]);
    let url = format!("http://{}/{at}", server.addr);
    let before = listed(&url);

    fs::remove_dir_all(root.join("served")).unwrap();
    repository(&root.join("served"));
    fs::write(root.join("served/more.txt"), "more\n").unwrap();
    ok(alt(&root.join("served"), &["add", "."]));
    ok(alt(&root.join("served"), &["commit", "-m", "more"]));
    let after = listed(&url);
    assert_ne!(after, before);
    let clone = tmp.path().join("clone");
    let cloned = git(tmp.path(), &["clone", "-q", &url, clone.to_str().unwrap()]);
    assert!(cloned.status.success(), "{cloned:?}");
    assert_eq!(
        fs::read_to_string(clone.join("more.txt")).unwrap(),
        "more\n"
    );
}

/// A repository of the root whose store does not open is one the server
/// failed to open: it is not said to be absent, as one of no such name is.
#[test]
fn a_repository_that_does_not_open_is_not_said_to_be_absent() {
    use std::io::{Read, Write};
    let tmp = alt_os::temp::tempdir().unwrap();
    let root = tmp.path().join("root");
    repository(&root.join("whole"));
    repository(&root.join("damaged"));
    fs::write(root.join("damaged/.alt/policy"), "no rule reads so\n").unwrap();
    let server = spawn_server_with_env(&[("ALT_SERVER_ROOT", root.to_str().unwrap())]);
    let answered = |name: &str| {
        let mut socket = std::net::TcpStream::connect(&server.addr).unwrap();
        let asked = format!(
            "GET /{name}/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: h\r\nConnection: close\r\n\r\n"
        );
        socket.write_all(asked.as_bytes()).unwrap();
        let mut answer = String::new();
        socket.read_to_string(&mut answer).unwrap();
        answer
    };
    assert!(answered("whole").starts_with("HTTP/1.1 200 "));
    let damaged = answered("damaged");
    assert!(damaged.starts_with("HTTP/1.1 500 "), "{damaged}");
    assert!(
        damaged.ends_with("the server could not open the repository"),
        "{damaged}"
    );
    // where it lies is told to nobody who asks
    assert!(!damaged.contains(root.to_str().unwrap()), "{damaged}");
    let absent = answered("absent");
    assert!(absent.starts_with("HTTP/1.1 404 "), "{absent}");
    assert!(absent.ends_with("repository not found"), "{absent}");
}

/// A signed push is signed over a nonce the server gave it with the refs,
/// and comes with it a request later. Between the two the repository is
/// closed: a relay asks for another, the one repository the server keeps
/// open, when the push comes and before it passes it on. The nonce is good
/// all the same.
#[test]
fn the_nonce_of_a_signed_push_is_good_though_its_repository_was_closed_meanwhile() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let tmp = alt_os::temp::tempdir().unwrap();
    let root = tmp.path().join("root");
    repository(&root.join("pushed"));
    repository(&root.join("other"));
    let server = spawn_server_with_env(&[
        ("ALT_SERVER_ROOT", root.to_str().unwrap()),
        ("ALT_SERVER_MAX_OPEN_REPOS", "1"),
    ]);
    let other = format!("http://{}/other/", server.addr);
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    let between = move || {
        assert!(listed(&other).contains("refs/heads/main"));
        counted.fetch_add(1, Ordering::SeqCst);
    };
    let relayed = crate::altd_server_relay::Relayed {
        before_push: Some(Arc::new(between)),
        ..Default::default()
    };
    let through = crate::altd_server_relay::relay(&server.addr, relayed);
    let url = format!("http://{through}/pushed/");
    let client = tmp.path().join("client");
    ok(alt(tmp.path(), &["clone", &url, client.to_str().unwrap()]));
    crate::altd_server::enable_signed_push(&client, &root.join("pushed"), "alice");
    // a push whose signature does not hold is one of nobody, and refused
    let policy = root.join("pushed/.alt/policy");
    fs::write(policy, "human:anonymous -> require-signed\n").unwrap();
    fs::write(client.join("file"), "more").unwrap();
    ok(alt(&client, &["add", "."]));
    ok(alt(&client, &["commit", "-m", "more"]));
    let push = alt(
        &client,
        &["push", "origin", "refs/heads/main:refs/heads/main"],
    );
    let told = String::from_utf8_lossy(&push.stderr).into_owned();
    assert!(push.status.success(), "{told}");
    assert_eq!(asked.load(Ordering::SeqCst), 1, "{told}");
}
