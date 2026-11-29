//! Credentials for the HTTP transports (git smart HTTP, LFS).

use alt_wire_http::{BasicAuth, GitTransport, Service, TransportError, UrlUser};

use super::Res;

/// The most bytes an answer of a git server that is read into memory may
/// have: a listing of its refs or of what a push did to them. Ten million
/// refs of a hundred bytes each fit.
pub(super) const ANSWER: u64 = 1 << 30;

/// A remote as its requests go out: the transport to its address, the user
/// before the host taken off it, and what a 401 from it is told with.
pub(super) struct Reached {
    unauthorized: String,
    pub(super) wire: GitTransport,
}

/// Build the transport for `url` under remote `remote_name`, with the
/// credentials [`credentials`] finds.
pub(super) fn build_transport(remote_name: &str, url: &str) -> Res<Reached> {
    let found = credentials(remote_name, url)?;
    let wire = GitTransport::new(found.url.as_str());
    Ok(Reached {
        unauthorized: found.unauthorized(remote_name),
        wire: match found.auth {
            Some(auth) => wire.with_auth(auth),
            None => wire,
        },
    })
}

impl Reached {
    pub(super) fn info_refs(&self, svc: Service, most: u64) -> Res<Vec<u8>> {
        let answer = self.wire.info_refs(svc, most);
        answer.map_err(|e| self.told(e))
    }

    pub(super) fn command(&self, svc: Service, body: &[u8], most: u64) -> Res<Vec<u8>> {
        let answer = self.wire.command(svc, body, most);
        answer.map_err(|e| self.told(e))
    }

    pub(super) fn command_stream(
        &self,
        svc: Service,
        body: &[u8],
    ) -> Res<Box<dyn std::io::Read + Send + Sync>> {
        let answer = self.wire.command_stream(svc, body);
        answer.map_err(|e| self.told(e))
    }

    /// `e`, and where the server wanted credentials it was not given, how to
    /// give them.
    fn told(&self, e: TransportError) -> Box<dyn std::error::Error> {
        match e {
            TransportError::HttpStatus { status: 401, .. } => {
                format!("{}\n{}", e.to_string().trim_end(), self.unauthorized).into()
            }
            e => e.into(),
        }
    }
}

/// Where requests to a remote go and what they carry.
pub(super) struct Credentials {
    /// The address, the `user[:password]@` before its host taken off.
    pub(super) url: String,
    pub(super) auth: Option<BasicAuth>,
    /// The user the address names, where no password was found for it.
    lacking: Option<String>,
}

impl Credentials {
    /// What a 401 from remote `remote_name` is told with: who the request
    /// was sent as, and the ways credentials are given.
    pub(super) fn unauthorized(&self, remote_name: &str) -> String {
        let sent = match (&self.auth, &self.lacking) {
            (Some(auth), _) => format!("the request was sent as user '{}'", auth.username),
            (None, Some(user)) => format!(
                "no password was found for user '{user}', and the request was sent without credentials"
            ),
            (None, None) => "the request was sent without credentials".to_owned(),
        };
        let key = env_key(remote_name);
        format!(
            "hint: {sent}; give the credentials of remote '{remote_name}' to a git credential \
             helper (`git credential approve`), or set ALT_HTTP_USER_{key} and ALT_HTTP_TOKEN_{key}"
        )
    }
}

fn env_key(remote_name: &str) -> String {
    remote_name
        .chars()
        .map(|c| {
            if c == '-' {
                '_'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect()
}

/// The address requests to `url` go to, the `user[:password]@` before its
/// host taken off, and the credentials they carry under remote
/// `remote_name`. Resolution order:
///
/// 1. Env vars: `ALT_HTTP_USER_<NAME>` + `ALT_HTTP_TOKEN_<NAME>` —
///    explicit, scripted runs. Always win, over a user in the address too.
/// 2. A user and a password in the address, as Git uses them: no helper is
///    asked.
/// 3. `git credential fill` — when alt finds a usable `git` on PATH it
///    asks it to resolve the URL, then forwards whatever username /
///    password the configured helper (osxkeychain, manager, store, …)
///    returns. A user in the address is the `username` the helper is asked
///    for. This is what makes alt push to GitHub Just Work for a
///    user who's already done `gh auth login` or `git push` once
///    before.
/// 4. Nothing — anonymous request. Public repos work, private repos
///    get HTTP 401 and a pointer at the auth options.
pub(super) fn credentials(remote_name: &str, url: &str) -> Res<Credentials> {
    let (url, named) = alt_wire_http::split_userinfo(url);
    let key = env_key(remote_name);
    let user = std::env::var(format!("ALT_HTTP_USER_{key}")).ok();
    let token = std::env::var(format!("ALT_HTTP_TOKEN_{key}")).ok();
    let mut lacking = None;
    let auth = match (user, token, named) {
        (Some(username), Some(token), _) => Some(BasicAuth { username, token }),
        (
            _,
            _,
            Some(UrlUser {
                username,
                password: Some(token),
            }),
        ) => Some(BasicAuth { username, token }),
        (_, _, named) => {
            let username = named.map(|named| named.username);
            // a line break would end the username and start a line of its own
            if username
                .as_deref()
                .is_some_and(|u| u.contains(['\n', '\r', '\0']))
            {
                return Err(format!(
                    "the username in the address of remote '{remote_name}' has a line break"
                )
                .into());
            }
            let found = git_credential_fill(&url, username.as_deref());
            lacking = username.filter(|_| found.is_none());
            found
        }
    };
    Ok(Credentials { url, auth, lacking })
}

/// Ask `git credential fill` to resolve auth for `url`, which names no user
/// before its host, as `username` when there is one. Returns `None` when:
/// - `git` isn't on PATH
/// - the URL can't be split into a protocol + host (alt-wire's
///   transport already rejects malformed URLs further down)
/// - `git credential` exits non-zero (no helper configured, helper
///   declined, …) — anonymous request is fine, public repos work
///
/// Successful invocations carry username/password back over stdout in
/// the canonical key=value form; we forward them to alt-wire as Basic
/// auth. The opt-out is `ALT_NO_CREDENTIAL_HELPER=1` for users who
/// prefer to fail fast on misconfigured helpers.
fn git_credential_fill(url: &str, username: Option<&str>) -> Option<BasicAuth> {
    if std::env::var_os("ALT_NO_CREDENTIAL_HELPER").is_some() {
        return None;
    }

    // Split scheme://host[:port]/...
    let scheme_split = url.find("://")?;
    let scheme = &url[..scheme_split];
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let after_scheme = &url[scheme_split + 3..];
    let host_end = after_scheme.find('/').unwrap_or(after_scheme.len());
    let host = &after_scheme[..host_end];
    let path_part = if host_end < after_scheme.len() {
        &after_scheme[host_end..]
    } else {
        "/"
    };

    // Prepare stdin: `protocol=…\nhost=…\n[username=…\n]path=…\n\n`
    let username = username
        .map(|username| format!("username={username}\n"))
        .unwrap_or_default();
    let stdin_body = format!(
        "protocol={scheme}\nhost={host}\n{username}path={path}\n\n",
        path = path_part.trim_start_matches('/'),
    );

    let mut child = std::process::Command::new("git")
        .args(["credential", "fill"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;

    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take()?;
        stdin.write_all(stdin_body.as_bytes()).ok()?;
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
    let username = username.unwrap_or_default();
    let password = password?;
    Some(BasicAuth {
        username,
        token: password,
    })
}
