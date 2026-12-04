//! A line of the access log comes after the answer it tells of: a test
//! that reads the log of a server waits for the line it wants, however
//! late it comes, and does not read what was written within some time.

use alt_os::process::{Command, Stdio};
use std::io::BufReader;

use crate::altd_server::Log;

/// A process writes a line, then the line wanted half a second later:
/// the log read has it.
#[test]
fn a_line_written_late_is_read() {
    let mut child = Command::new("sh")
        .args([
            "-c",
            r#"echo started >&2; sleep 0.5; echo '{"path":"/info/refs"}' >&2"#,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = BufReader::new(child.stderr.take().unwrap());
    let log = Log::of(stderr).until(|log| log.contains("\"path\":\"/info/refs"));
    assert!(log.starts_with("started\n"), "{log}");
    assert!(child.wait().unwrap().success());
}
