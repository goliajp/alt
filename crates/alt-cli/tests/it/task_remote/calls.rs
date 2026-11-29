//! The commands the clients of these tests run: `alt` and `git`, each as one of them.
use super::*;

pub(super) fn run(root: &Path, token: &str, args: &[&str]) -> Output {
    crate::alt_command()
        .current_dir(root)
        .args(args)
        .env("ALT_NO_DAEMON", "1")
        .env("ALT_SERVER_TOKEN", token)
        .env("USER", "remote-test")
        .env("GIT_AUTHOR_NAME", "remote-test")
        .env("GIT_AUTHOR_EMAIL", "remote@test")
        .env_remove("ALT_PROTECTED_OVERRIDE")
        .output()
        .unwrap()
}
pub(super) fn ok(root: &Path, token: &str, args: &[&str]) -> Output {
    let output = run(root, token, args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}
pub(super) fn value(root: &Path, token: &str, args: &[&str]) -> Value {
    alt_json::from_slice(&ok(root, token, args).stdout).unwrap()
}
pub(super) fn git(root: &Path, token: &str, args: &[&str]) -> Vec<u8> {
    let output = alt_testutil::git_command()
        .current_dir(root)
        .args(["-c", "protocol.version=2"])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "http.extraHeader")
        .env(
            "GIT_CONFIG_VALUE_0",
            format!("Authorization: Bearer {token}"),
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}
pub(super) fn connect(root: &Path, server: &Server, token: &str, name: &str) {
    value(
        root,
        token,
        &[
            "task",
            "remote",
            "connect",
            name,
            "--url",
            &server.url,
            "--repository",
            "repository",
            "--receipt-key",
            &server.receipt_key(),
            "--allow-loopback-http",
            "--json",
        ],
    );
}
pub(super) fn preview(root: &Path, token: &str, name: &str, plan: &Value, path: &Path) -> Value {
    std::fs::write(path, alt_json::to_vec(plan).unwrap()).unwrap();
    value(
        root,
        token,
        &[
            "task",
            "remote",
            "preview",
            name,
            "--plan",
            path.to_str().unwrap(),
            "--json",
        ],
    )
}
pub(super) fn string<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap()
}
