//! Credentials for the HTTP transports (git smart HTTP, LFS).

use alt_wire_http::{BasicAuth, GitTransport, Service, TransportError};

use super::Res;

mod helper;
use helper::git_credential_fill;

/// The most bytes an answer of a git server that is read into memory may
/// have: a listing of its refs or of what a push did to them. Ten million
/// refs of a hundred bytes each fit.
pub(super) const ANSWER: u64 = 1 << 30;

/// A remote as its requests go out: the transport to its address, the user
/// before the host taken off it, and the credentials they carry.
pub(super) struct Reached {
    /// the name it is configured under; none for an address given as it is
    remote: Option<String>,
    found: Credentials,
    pub(super) wire: GitTransport,
}

/// Build the transport for `url`, the address of remote `remote_name` or
/// one given as it is, with the credentials [`credentials`] finds.
pub(super) fn build_transport(remote_name: Option<&str>, url: &str) -> Res<Reached> {
    let found = credentials(remote_name, url)?;
    Ok(Reached {
        remote: remote_name.map(str::to_owned),
        wire: found.wire(),
        found,
    })
}

impl Reached {
    /// The first request to a remote: one refused for the empty password of
    /// the user the address names is sent again, where a helper has one.
    pub(super) fn info_refs(&mut self, svc: Service, most: u64) -> Res<Vec<u8>> {
        let mut answer = self.wire.info_refs(svc, most);
        if matches!(answer, Err(TransportError::HttpStatus { status: 401, .. }))
            && self.found.asks_helper()
        {
            self.wire = self.found.wire();
            answer = self.wire.info_refs(svc, most);
        }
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
                let hint = self.found.unauthorized(self.remote.as_deref());
                format!("{}\n{hint}", e.to_string().trim_end()).into()
            }
            e => e.into(),
        }
    }
}

/// Where requests to a remote go and what they carry.
pub(super) struct Credentials {
    /// The address, the `user[:password]@` before its host taken off.
    url: String,
    auth: Option<BasicAuth>,
    /// Whether the user is the one the address names, sent with an empty
    /// password for want of one.
    lacking: bool,
    /// Whether no helper was asked yet for a password of that user.
    unasked: bool,
}

impl Credentials {
    fn wire(&self) -> GitTransport {
        let wire = GitTransport::new(self.url.as_str());
        match &self.auth {
            Some(auth) => wire.with_auth(auth.clone()),
            None => wire,
        }
    }

    /// After a 401 for the user of the address with an empty password: asks
    /// a helper for that user, once, and tells whether it gave a password.
    /// Git asks in this order, so a token written as the user is sent as it
    /// is and nobody is asked for a password it does not need.
    fn asks_helper(&mut self) -> bool {
        if !std::mem::take(&mut self.unasked) {
            return false;
        }
        let user = self.auth.as_ref().map(|auth| auth.username.as_str());
        let Some(found) = git_credential_fill(&self.url, user) else {
            return false;
        };
        (self.auth, self.lacking) = (Some(found), false);
        true
    }

    /// The contents `missing` names, from the LFS endpoint of remote
    /// `remote_name`. The batch request alone carries these credentials: a
    /// 401 to it is told with how to give them, one from where the contents
    /// are is not.
    pub(super) fn lfs_download(
        mut self,
        remote_name: &str,
        missing: &[alt_lfs::Pointer],
    ) -> Res<Vec<(alt_lfs::Pointer, Vec<u8>)>> {
        let endpoint = alt_lfs::endpoint_for(&self.url);
        let batch = format!("{endpoint}/objects/batch");
        let refused = |e: &alt_lfs::Error| matches!(e, alt_lfs::Error::Http { status: Some(401), url, .. } if *url == batch);
        loop {
            let auth = self.auth.clone().map(|a| (a.username, a.token));
            match alt_lfs::Client::new(endpoint.as_str(), auth).download(missing) {
                Err(e) if refused(&e) && self.asks_helper() => {}
                Err(e) if refused(&e) => {
                    let hint = self.unauthorized(Some(remote_name));
                    return Err(format!("{e}\n{hint}").into());
                }
                done => return Ok(done?),
            }
        }
    }

    /// What a 401 from remote `remote_name`, or from an address given as it
    /// is, is told with: who the request was sent as, and the ways
    /// credentials are given.
    fn unauthorized(&self, remote_name: Option<&str>) -> String {
        let user = self
            .auth
            .as_ref()
            .map(|auth| alt_wire_http::escaped(&auth.username));
        let sent = match (user, self.lacking) {
            (Some(user), true) => format!(
                "no password was found for user '{user}', and the request was sent as that user with an empty password"
            ),
            (Some(user), false) => format!("the request was sent as user '{user}'"),
            (None, _) => "the request was sent without credentials".to_owned(),
        };
        let helper = match helper_is_off() {
            true => "",
            false => "give them to a git credential helper (`git credential approve`), or ",
        };
        match remote_name {
            Some(name) => format!(
                "hint: {sent}; for the credentials of remote '{name}', {helper}\
                 set ALT_HTTP_USER_{key} and ALT_HTTP_TOKEN_{key}",
                key = env_key(name)
            ),
            None => format!(
                "hint: {sent}; for the credentials of an address given as it is, {helper}\
                 write the user before its host; no ALT_HTTP_USER_<REMOTE> and \
                 ALT_HTTP_TOKEN_<REMOTE> is used for it"
            ),
        }
    }
}

/// `ALT_NO_CREDENTIAL_HELPER`: the opt-out for users who prefer to fail fast
/// on misconfigured helpers.
fn helper_is_off() -> bool {
    std::env::var_os("ALT_NO_CREDENTIAL_HELPER").is_some()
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
///    They are those of a remote: an address given as it is, under no
///    name, is sent the credentials of none.
/// 2. A user and a password in the address, as Git uses them: no helper is
///    asked.
/// 3. A user in the address without a password: that user with an empty
///    password, as Git sends it. A token written as the user works so.
///    Refused with a 401, the next step is taken for that user.
/// 4. `git credential fill` — when alt finds a usable `git` on PATH it
///    asks it to resolve the URL, then forwards whatever username /
///    password the configured helper (osxkeychain, manager, store, …)
///    returns. This is what makes alt push to GitHub Just Work for a
///    user who's already done `gh auth login` or `git push` once
///    before.
/// 5. Nothing — anonymous request. Public repos work, private repos
///    get HTTP 401 and a pointer at the auth options.
pub(super) fn credentials(remote_name: Option<&str>, url: &str) -> Res<Credentials> {
    let whose = match remote_name {
        Some(name) => format!("the address of remote '{name}'"),
        None => "the address".to_owned(),
    };
    let (url, named) = alt_wire_http::split_userinfo(url).map_err(|e| format!("{whose} {e}"))?;
    let of = |what: &str| std::env::var(format!("ALT_HTTP_{what}_{}", env_key(remote_name?))).ok();
    let (user, token) = (of("USER"), of("TOKEN"));
    let mut lacking = false;
    let auth = match (user, token, named) {
        (Some(username), Some(token), _) => Some(BasicAuth { username, token }),
        (_, _, Some(named)) => {
            lacking = named.password.is_none();
            Some(named.basic())
        }
        (_, _, None) => git_credential_fill(&url, None),
    };
    let unasked = lacking;
    Ok(Credentials {
        url,
        auth,
        lacking,
        unasked,
    })
}
