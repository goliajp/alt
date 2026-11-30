//! The server behind HTTP basic credentials: a request without the ones it
//! was started with is answered 401, and every request is kept, with the
//! host it named and who it was sent as.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// What a request that is not let in is answered with.
pub(super) const REFUSAL: &[u8] = b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"test\"\r\nContent-Type: text/plain\r\nContent-Length: 24\r\nConnection: close\r\n\r\nAuthentication required\n";

pub struct Guard {
    /// `user:password`, the one pair let in.
    admitted: String,
    seen: Mutex<Vec<(String, Option<String>)>>,
}

/// [`super::spawn`], letting in `user` with `password` only. Returns the
/// `host:port` the server listens at.
pub fn spawn_guarded(repo_dir: PathBuf, user: &str, password: &str) -> (String, Arc<Guard>) {
    let guard = Arc::new(Guard {
        admitted: format!("{user}:{password}"),
        seen: Mutex::new(Vec::new()),
    });
    let url = super::serve(repo_dir, Vec::new(), Some(guard.clone()));
    (url.strip_prefix("http://").unwrap().to_owned(), guard)
}

impl Guard {
    /// Keeps the request, and tells whether it is let in.
    pub(super) fn admits(&self, host: String, authorization: Option<String>) -> bool {
        let sent_as = authorization.map(|value| {
            let encoded = value.strip_prefix("Basic ").expect("basic credentials");
            String::from_utf8(alt_base64::STANDARD.decode(encoded).unwrap()).unwrap()
        });
        let admitted = sent_as.as_deref() == Some(self.admitted.as_str());
        self.seen.lock().unwrap().push((host, sent_as));
        admitted
    }

    /// The `Host` and the `user:password` of every request so far.
    pub fn seen(&self) -> Vec<(String, Option<String>)> {
        self.seen.lock().unwrap().clone()
    }
}
