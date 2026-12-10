//! A repository so far down that the path of `.alt/daemon.sock` has no
//! room in the address of a local socket: its daemon listens at a place
//! of its own and serves the commands, however the path to it is written.

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::like_git::{alt, alt_daemon, alt_served, alt_served_idle, ok};

#[test]
fn a_repository_whose_socket_has_no_room_at_its_name_is_served_by_its_daemon() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let repo = tmp.path().join("d".repeat(60)).join("e".repeat(60));
    std::fs::create_dir_all(&repo).unwrap();
    assert!(repo.join(".alt/daemon.sock").as_os_str().len() > 108);
    ok(alt(&repo, &["init"]));
    std::fs::write(repo.join("f"), "f\n").unwrap();
    ok(alt_served(&repo, &["add", "f"]));
    let pid = || std::fs::read_to_string(repo.join(".alt/daemon.meta")).unwrap();
    let first = pid().lines().next().unwrap().to_owned();
    // by a shorter way to the same directory, the same daemon
    let link = tmp.path().join("l");
    std::os::unix::fs::symlink(&repo, &link).unwrap();
    let status = ok(alt_served(&link, &["status", "--porcelain"]));
    assert_eq!(status, "A  f\n");
    assert_eq!(pid().lines().next().unwrap(), first);
    assert!(!repo.join(".alt/daemon.sock").exists());
}

/// A repository under `top` as far down as the one above, served once.
fn deep(top: &Path) -> PathBuf {
    deep_with(top, "f", "1500")
}

/// [`deep`], with `file` added by a daemon that leaves once no request
/// came for `idle_ms`.
fn deep_with(top: &Path, file: &str, idle_ms: &str) -> PathBuf {
    let repo = top.join("d".repeat(60)).join("e".repeat(60));
    std::fs::create_dir_all(&repo).unwrap();
    ok(alt(&repo, &["init"]));
    std::fs::write(repo.join(file), "f\n").unwrap();
    ok(alt_served_idle(&repo, &["add", file], idle_ms));
    repo
}

/// The process `daemon.meta` of `repo` names.
fn daemon(repo: &Path) -> u32 {
    let meta = std::fs::read_to_string(repo.join(".alt/daemon.meta")).unwrap();
    meta.lines().next().unwrap().parse().unwrap()
}

/// A repository made again where one was, while the daemon of the one
/// before listens on: the new one is served by a daemon of its own,
/// which goes on serving it once the one before has ended.
#[test]
fn a_repository_made_again_at_the_same_path_is_served_by_a_daemon_of_its_own() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let top = tmp.path().join("one");
    let before = daemon(&deep_with(&top, "f", "3000"));
    std::fs::remove_dir_all(&top).unwrap();
    let repo = deep_with(&top, "g", "30000");
    let after = daemon(&repo);
    assert_ne!(after, before);
    // the one before ends of itself, and takes away only what is its own
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !alt_os::process::ended(before) {
        assert!(std::time::Instant::now() < until, "{before} did not end");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let status = ok(alt_served_idle(&repo, &["status", "--porcelain"], "30000"));
    assert_eq!(status, "A  g\n");
    assert_eq!(daemon(&repo), after);
}

/// Two repositories whose directories change places while their daemons
/// listen: a command in each is run on that one.
#[test]
fn repositories_that_change_places_are_each_run_on_their_own() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let [one, two, old] = ["one", "two", "old"].map(|name| tmp.path().join(name));
    let first = deep_with(&one, "a", "30000");
    deep_with(&two, "b", "30000");
    std::fs::rename(&one, &old).unwrap();
    std::fs::rename(&two, &one).unwrap();
    // what the daemon of the first notes it served goes where it was
    // told as it started: under the path that is the second's now
    let served = || std::fs::read_to_string(first.join(".alt/served")).unwrap();
    let was = served();
    let status = ok(alt_daemon(&first, &["status", "--porcelain"]));
    assert_eq!(status, "A  b\n");
    assert_eq!(served(), was, "the daemon of the other repository ran it");
    let moved = old.join(first.strip_prefix(&one).unwrap());
    let status = ok(alt_daemon(&moved, &["status", "--porcelain"]));
    assert_eq!(status, "A  a\n");
}

#[test]
fn what_a_daemon_killed_outright_left_away_goes_once_its_repository_has() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let one = deep(&tmp.path().join("one"));
    let alt_dir = std::fs::canonicalize(one.join(".alt")).unwrap();
    let base = format!("/tmp/alt-{}", alt_os::sys::geteuid());
    let own = std::fs::read_dir(&base)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|own| {
            std::fs::read(own.join("at")).ok() == Some(alt_dir.as_os_str().as_bytes().to_vec())
        })
        .expect("the directory the daemon is bound in");
    assert!(own.join("daemon.sock").exists());
    let meta = std::fs::read_to_string(one.join(".alt/daemon.meta")).unwrap();
    let pid: i32 = meta.lines().next().unwrap().parse().unwrap();
    alt_os::sys::kill(pid, alt_os::sys::SIGKILL).unwrap();
    std::fs::remove_dir_all(tmp.path().join("one")).unwrap();
    assert!(own.join("daemon.sock").exists());
    // the next daemon to be bound away clears it
    deep(&tmp.path().join("two"));
    assert!(!own.exists());
}
