//! A repository so far down that the path of `.alt/daemon.sock` has no
//! room in the address of a local socket: its daemon listens at a place
//! of its own and serves the commands, however the path to it is written.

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
