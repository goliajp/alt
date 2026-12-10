//! What the server writes for a time is in a directory of its own, which is its
//! owner's alone; what a server that was ended left behind is removed by the
//! next one to start.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::altd_server::spawn_server_with_env;
use crate::altd_server_slow_peers::{listed, noise};
use crate::altd_server_untrusted::repository;

/// the directories of servers under `parent`
fn directories(parent: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(parent)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("altd-server.")
        })
        .collect();
    found.sort();
    found
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_server_has_a_directory_of_its_own_and_removes_the_one_an_ended_server_left() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    let parent = tmp.path().join("temp");
    // what a server that was ended left, and what is no server's
    let left = parent.join("altd-server.left");
    std::fs::create_dir_all(left.join("request")).unwrap();
    std::fs::write(left.join("lock"), b"").unwrap();
    std::fs::write(left.join("request/body"), b"of a push that never ended").unwrap();
    std::fs::write(parent.join("other"), b"kept").unwrap();
    let env = [
        ("ALT_SERVER_REPO", origin.to_str().unwrap()),
        ("ALT_SERVER_TEMP_DIR", parent.to_str().unwrap()),
    ];

    let first = spawn_server_with_env(&env);
    let of_first = directories(&parent);
    assert_eq!(of_first.len(), 1, "{of_first:?}");
    assert_ne!(of_first[0], left);
    assert_eq!(mode(&of_first[0]), 0o700);
    assert_eq!(mode(&of_first[0].join("bases")), 0o700);
    assert!(of_first[0].join("lock").is_file() && parent.join("other").is_file());
    assert!(listed(&format!("http://{}/", first.addr)).is_some());

    // a second beside it leaves the directory of the first, which runs
    let second = spawn_server_with_env(&env);
    let of_both = directories(&parent);
    assert_eq!(of_both.len(), 2, "{of_both:?}");
    assert!(of_both.contains(&of_first[0]));
    assert!(listed(&format!("http://{}/", first.addr)).is_some());

    // the first is ended where it stands: the next to start removes what it left
    drop(first);
    assert!(of_first[0].is_dir());
    let _third = spawn_server_with_env(&env);
    let of_two = directories(&parent);
    assert_eq!(of_two.len(), 2, "{of_two:?}");
    assert!(!of_two.contains(&of_first[0]));
    assert!(listed(&format!("http://{}/", second.addr)).is_some());
}

#[test]
fn a_server_that_ends_by_itself_or_is_asked_to_removes_its_directory() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    let parent = tmp.path().join("temp");
    std::fs::create_dir(&parent).unwrap();
    let env = [
        ("ALT_SERVER_REPO", origin.to_str().unwrap()),
        ("ALT_SERVER_TEMP_DIR", parent.to_str().unwrap()),
    ];
    let mut first = spawn_server_with_env(&env);
    let of_first = directories(&parent);
    assert_eq!(of_first.len(), 1, "{of_first:?}");

    // one that cannot listen where the first does ends at once
    let second = crate::apart_command(env!("CARGO_BIN_EXE_altd-server"))
        .args(["--bind", &first.addr])
        .envs(env)
        .output()
        .unwrap();
    assert_eq!(second.status.code(), Some(2), "{second:?}");
    assert_eq!(directories(&parent), of_first);

    let pid = first.child.id() as i32;
    alt_os::sys::kill(pid, alt_os::sys::SIGTERM).unwrap();
    assert!(first.child.wait().unwrap().success());
    assert_eq!(directories(&parent), Vec::<PathBuf>::new());
}

/// A server asked to end while a worker makes the pack of a clone of some
/// tens of megabytes, which takes it seconds, ends once its time to end, a
/// twentieth of a second, runs out, and removes its directory all the same.
#[test]
fn a_server_whose_time_to_end_runs_out_removes_its_directory() {
    use std::io::{Read, Write};
    let tmp = alt_os::temp::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    repository(&origin);
    std::fs::write(origin.join("noise"), noise(48 << 20)).unwrap();
    crate::altd_server::ok(crate::altd_server::alt(&origin, &["add", "."]));
    crate::altd_server::ok(crate::altd_server::alt(&origin, &["commit", "-m", "noise"]));
    let parent = tmp.path().join("temp");
    std::fs::create_dir(&parent).unwrap();
    let mut server = spawn_server_with_env(&[
        ("ALT_SERVER_REPO", origin.to_str().unwrap()),
        ("ALT_SERVER_TEMP_DIR", parent.to_str().unwrap()),
        // the head of the response goes out as the pack begins to be made
        ("ALT_SERVER_KEEPALIVE_MS", "1"),
        ("ALT_SERVER_SHUTDOWN_DEADLINE_MS", "50"),
    ]);
    assert_eq!(directories(&parent).len(), 1);
    let refs = listed(&format!("http://{}/", server.addr)).unwrap();
    let head = refs.split_whitespace().next().unwrap();
    let pkt = |line: &str| format!("{:04x}{line}", line.len() + 4);
    let want = pkt(&format!("want {head}\n"));
    let command = [
        &pkt("command=fetch\n"),
        "0001",
        &want,
        &pkt("done\n"),
        "0000",
    ]
    .concat();
    let request = format!(
        "POST /git-upload-pack HTTP/1.1\r\nHost: h\r\nGit-Protocol: version=2\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{command}",
        command.len()
    );
    let mut clone = std::net::TcpStream::connect(&server.addr).unwrap();
    clone.write_all(request.as_bytes()).unwrap();
    let mut begun = [0u8; 12];
    clone.read_exact(&mut begun).unwrap();
    assert_eq!(&begun, b"HTTP/1.1 200");
    let pid = server.child.id() as i32;
    alt_os::sys::kill(pid, alt_os::sys::SIGTERM).unwrap();
    assert!(server.child.wait().unwrap().success());
    let mut said = String::new();
    let stderr = server.stderr.take().unwrap();
    std::io::BufReader::new(stderr)
        .read_to_string(&mut said)
        .unwrap();
    assert!(said.contains("graceful shutdown timed out"), "{said}");
    assert_eq!(directories(&parent), Vec::<PathBuf>::new());
}
