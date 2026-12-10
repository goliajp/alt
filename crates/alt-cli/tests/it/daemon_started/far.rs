//! A repository so far down that the path of `.alt/daemon.sock` has no
//! room in the address of a local socket: its daemon listens at a place
//! of its own and serves the commands, however the path to it is written.

use std::os::unix::ffi::OsStrExt;

use crate::like_git::{alt, alt_served, ok};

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
fn deep(top: &std::path::Path) -> std::path::PathBuf {
    let repo = top.join("d".repeat(60)).join("e".repeat(60));
    std::fs::create_dir_all(&repo).unwrap();
    ok(alt(&repo, &["init"]));
    std::fs::write(repo.join("f"), "f\n").unwrap();
    ok(alt_served(&repo, &["add", "f"]));
    repo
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
