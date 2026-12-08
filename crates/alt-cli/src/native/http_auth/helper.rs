//! What a git credential helper has for an address.

use alt_wire_http::BasicAuth;

/// Ask `git credential fill` to resolve auth for `url`, which names no user
/// before its host, as `username` when there is one. Returns `None` when:
/// - `ALT_NO_CREDENTIAL_HELPER` is set
/// - `git` isn't on PATH
/// - the URL can't be split into a protocol + host (alt-wire's
///   transport already rejects malformed URLs further down)
/// - `git credential` exits non-zero (no helper configured, helper
///   declined, …) — anonymous request is fine, public repos work
///
/// Successful invocations carry username/password back over stdout in
/// the canonical key=value form; we forward them to alt-wire as Basic
/// auth.
pub(super) fn git_credential_fill(url: &str, username: Option<&str>) -> Option<BasicAuth> {
    if super::helper_is_off() {
        return None;
    }
    let asked = fill_request(url, username)?;
    let mut child = alt_os::process::Command::new("git")
        .args(["credential", "fill"])
        .stdin(alt_os::process::Stdio::piped())
        .stdout(alt_os::process::Stdio::piped())
        .stderr(alt_os::process::Stdio::null())
        .spawn()
        .ok()?;

    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take()?;
        stdin.write_all(asked.as_bytes()).ok()?;
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let body = std::str::from_utf8(&output.stdout).ok()?;
    let mut username: Option<String> = None;
    let mut password: Option<String> = None;
    for line in body.lines() {
        if let Some(rest) = line.strip_prefix("username=") {
            username = Some(rest.to_owned());
        } else if let Some(rest) = line.strip_prefix("password=") {
            password = Some(rest.to_owned());
        }
    }
    Some(BasicAuth {
        username: username.unwrap_or_default(),
        token: password?,
    })
}

/// What `git credential fill` is asked for `url`:
/// `protocol=…\nhost=…\n[username=…\n]path=…\n\n`.
fn fill_request(url: &str, username: Option<&str>) -> Option<String> {
    // Split scheme://host[:port]/...
    let scheme_split = url.find("://")?;
    let scheme = url[..scheme_split].to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let (host, path) = match url[scheme_split + 3..].split_once('/') {
        Some((host, path)) => (host, path.trim_start_matches('/')),
        None => (&url[scheme_split + 3..], ""),
    };
    let username = username
        .map(|username| format!("username={username}\n"))
        .unwrap_or_default();
    Some(format!(
        "protocol={scheme}\nhost={host}\n{username}path={path}\n\n"
    ))
}
