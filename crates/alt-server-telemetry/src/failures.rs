//! Failures told to whoever runs the server, which no response carries.

/// Reports failures of work that no request waits for.
#[derive(Clone)]
pub struct BackgroundLog(tracing::Dispatch);
impl BackgroundLog {
    /// captures the logging of the calling thread, for use on another
    pub fn current() -> Self {
        Self(tracing::dispatcher::get_default(Clone::clone))
    }
    pub fn failed(&self, task: &'static str, repository: &str, error: &dyn std::fmt::Display) {
        tracing::dispatcher::with_default(&self.0, || {
            tracing::warn!(target: "alt_server_telemetry", event = "background.failed", task, repository, error = %error);
        });
    }
}

/// Reports that a request failed for what the server stores, with what it
/// failed with and the pack segment it was found in, where it was in one: the
/// one who asked is told only that it is so.
pub fn storage_failed(repository: &str, segment: Option<&str>, error: &dyn std::fmt::Display) {
    failed(Some(repository), segment, error);
}

/// [`storage_failed`] of the request that is worked on, with the repository
/// it is for where it is for one.
pub fn storage_unavailable(error: &dyn std::fmt::Display) {
    let repository = crate::Trace::current().and_then(|trace| trace.repository());
    failed(repository.as_ref().map(crate::Id::as_str), None, error);
}

fn failed(repository: Option<&str>, segment: Option<&str>, error: &dyn std::fmt::Display) {
    let trace = crate::Trace::current();
    let trace_id = trace.as_ref().map(crate::Trace::id);
    tracing::error!(target: "alt_server_telemetry", event = "storage.failed", trace_id, repository, segment, error = %error);
}

/// Reports that the file of a segment a push wrote was not there when its
/// publication came to it. The push is told to come again, which writes the
/// file anew; that something takes the files of pushes under way is for
/// whoever runs the server to know.
pub fn segment_gone(repository: &str, segment: &str) {
    let trace = crate::Trace::current();
    let trace_id = trace.as_ref().map(crate::Trace::id);
    tracing::warn!(target: "alt_server_telemetry", event = "segment.gone", trace_id, repository, segment);
}

/// Reports that a sign-in was failed for the attempts made on the account it
/// names, and not for its password. Whoever made it is answered as for a wrong
/// password; the account is named neither there nor here.
pub fn sign_in_held() {
    let trace = crate::Trace::current();
    let trace_id = trace.as_ref().map(crate::Trace::id);
    tracing::warn!(target: "alt_server_telemetry", event = "sign_in.held", trace_id);
}

/// Reports, as the server begins to serve, the repositories named as a path
/// it answers for itself: their pages are not reached under this version,
/// and Git and the API answer for them as for any other.
pub fn repositories_without_pages(repositories: &str) {
    tracing::warn!(target: "alt_server_telemetry", event = "repositories.without_pages", repositories, consequence = "the pages of these repositories are not reached; Git at /git/ and the API answer for them as before");
}
