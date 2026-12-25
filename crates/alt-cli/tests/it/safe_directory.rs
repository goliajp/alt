//! A repository that belongs to another user is not opened, as by git,
//! unless the user's configuration names it in `safe.directory`.

use crate::like_git::{Pair, ok};

#[cfg(target_os = "linux")]
mod owned;

/// What the server at `addr` answers a request for the refs of `name`.
fn answered(addr: &impl std::fmt::Display, name: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(addr.to_string()).unwrap();
    let request = format!("GET /{name}/info/refs?service=git-upload-pack HTTP/1.0\r\n\r\n");
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

#[test]
fn a_server_of_many_serves_what_lies_right_under_its_root_and_tells_no_path() {
    let pair = Pair::new();
    pair.write("f", "f\n");
    pair.commit_all("one");
    // a root inside a repository, with a repository and a plain
    // directory in it
    let root = pair.alt.join("served");
    std::fs::create_dir_all(root.join("plain/deeper")).unwrap();
    std::fs::create_dir_all(root.join("held")).unwrap();
    ok(crate::like_git::alt(&root.join("held"), &["init", "."]));
    let env = [("ALT_SERVER_ROOT", root.to_str().unwrap())];
    let mut many = crate::altd_server::spawn_server_with_env(&env);
    let found = answered(&many.addr, "held");
    assert!(
        found.starts_with("HTTP/1.0 200") || found.starts_with("HTTP/1.1 200"),
        "{found}"
    );
    // no repository above the one asked for is served in its place
    let above = pair.alt.parent().unwrap().to_str().unwrap().to_owned();
    for name in ["plain", ".", "plain/deeper", "none", ".alt", "%2e"] {
        let refused = answered(&many.addr, name);
        let head = refused.lines().next().unwrap_or_default().to_owned();
        assert!(
            head.contains(" 404") || head.contains(" 400"),
            "{name}: {refused}"
        );
        assert!(!refused.contains(&above), "{name}: {refused}");
        assert!(
            !refused.contains("service=git-upload-pack\n"),
            "{name}: {refused}"
        );
    }
    // a directory of the root with no repository of its own is refused
    // before any repository is looked for
    many.log_until(|log| log.contains("repo 'plain' not found under server root"));
    // a server of one repository named by a directory inside another
    // does not start on the one above it: the directory has no store of
    // its own to open
    let mut cmd = crate::apart_command(env!("CARGO_BIN_EXE_altd-server"));
    cmd.args(["--bind", "127.0.0.1:0"])
        .env("ALT_SERVER_REPO", root.join("plain/deeper"))
        .stdout(alt_os::process::Stdio::null())
        .stderr(alt_os::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut said = String::new();
    let mut stderr = std::io::BufReader::new(child.stderr.take().unwrap());
    while std::io::BufRead::read_line(&mut stderr, &mut said).unwrap() != 0 {
        if said.contains("listening on ") {
            let _ = child.kill();
            panic!("the server started: {said}");
        }
    }
    assert!(!child.wait().unwrap().success(), "{said}");
    assert!(said.contains("opening repo: "), "{said}");
}
