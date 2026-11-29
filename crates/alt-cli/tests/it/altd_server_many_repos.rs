//! A root of many repositories: what the server keeps open of them, and
//! what it does once it can open nothing more.

use std::fs;
use std::path::Path;

use crate::altd_server::{alt, ok, spawn_server_with_env};
use crate::altd_server_pack_limits::git;
use crate::altd_server_untrusted::repository;

/// A server started by hand, ended when the test lets go of it.
#[cfg(target_os = "linux")]
struct Ended(std::process::Child);

#[cfg(target_os = "linux")]
impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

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

/// The processor time, in ticks, the process `pid` has used.
#[cfg(target_os = "linux")]
fn ticks(pid: u32) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let fields: Vec<&str> = stat
        .rsplit(')')
        .next()
        .unwrap()
        .split_whitespace()
        .collect();
    fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()
}

/// A server that may have forty-eight files open is sent more
/// connections than that. It takes as many as leave it files to answer
/// with; while it can take no more it waits, and does not spend its time
/// finding again and again that it cannot; once they are gone it answers,
/// though it has not yet closed every one of them.
#[cfg(target_os = "linux")]
#[test]
fn a_server_that_can_take_no_more_connections_waits_for_one_to_end() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::Duration;
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    let start = "ulimit -n 48 && exec \"$0\" --bind 127.0.0.1:0";
    let mut child = Command::new("sh")
        .args(["-c", start, env!("CARGO_BIN_EXE_altd-server")])
        .env("ALT_SERVER_REPO", &origin)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = BufReader::new(child.stderr.take().unwrap());
    // ended with the test, however the test ends
    let child = Ended(child);
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        while said.read_line(&mut line).is_ok_and(|read| read > 0) {
            if let Some(at) = line.find("listening on ") {
                let address = line[at + "listening on ".len()..].split_whitespace().next();
                let _ = tell.send(address.unwrap().to_owned());
            }
            line.clear();
        }
    });
    let address = told.recv_timeout(Duration::from_secs(60));
    let address = address.expect("the server did not say where it listens");
    let held: Vec<_> = (0..120)
        .map(|_| std::net::TcpStream::connect(&address).unwrap())
        .collect();
    // every connection it has room for is open by now
    std::thread::sleep(Duration::from_secs(1));
    // a quarter of its files are connections, each a socket and the handle
    // it is watched through; the listener is one more
    let sockets = fs::read_dir(format!("/proc/{}/fd", child.0.id())).unwrap();
    let socket = |entry: &fs::DirEntry| {
        let to = fs::read_link(entry.path());
        to.is_ok_and(|to| to.to_string_lossy().starts_with("socket:"))
    };
    let sockets = sockets.map(|entry| entry.unwrap()).filter(socket).count();
    assert!(sockets <= 48 / 4 * 2 + 1, "{sockets} sockets open");
    let before = ticks(child.0.id());
    std::thread::sleep(Duration::from_secs(2));
    let spent = ticks(child.0.id()) - before;
    drop(held);
    let answered = listed(&format!("http://{address}/"));
    drop(child);
    // two seconds are two hundred ticks of one thread that does not wait
    assert!(spent < 40, "{spent} ticks in two seconds");
    assert!(answered.contains("refs/heads/main"), "{answered}");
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
