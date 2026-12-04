//! A line of the access log comes after the answer it tells of: a test
//! that reads the log waits for the line it wants, however late it comes,
//! and does not read what was written within some time.

use std::time::Duration;

use crate::altd_server::{alt, ok, spawn_server_with_env};

/// The server answers a fetch of its refs and writes the line of the
/// access log only once the test lets it, well after the answer: the log
/// read has the line.
#[test]
fn a_line_of_the_access_log_written_late_is_read() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    std::fs::create_dir_all(&origin).unwrap();
    ok(alt(&origin, &["init", "."]));
    std::fs::write(origin.join("a.txt"), "a\n").unwrap();
    ok(alt(&origin, &["add", "."]));
    ok(alt(&origin, &["commit", "-m", "a"]));
    let gate = tmp.path().join("let-it-log");
    let mut server = spawn_server_with_env(&[
        ("ALT_SERVER_REPO", origin.to_str().unwrap()),
        ("ALT_SERVER_TEST_LOG_AFTER", gate.to_str().unwrap()),
    ]);
    let listed = std::process::Command::new("git")
        .args(["ls-remote", &format!("http://{}/", server.addr)])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(listed.status.success());
    let late = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        std::fs::write(gate, "").unwrap();
    });
    let log = server.log_until(|log| log.contains("\"path\":\"/info/refs"));
    late.join().unwrap();
    assert!(log.lines().any(|l| l.starts_with('{')), "{log}");
}
