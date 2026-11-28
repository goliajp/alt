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

/// Reports that a request found a pack segment the server stores unread, with
/// what the read ended in: the one who asked is told only that it is so.
pub fn stored_unread(repository: &str, segment: &str, error: &dyn std::fmt::Display) {
    let trace = crate::Trace::current();
    let trace_id = trace.as_ref().map(crate::Trace::id);
    tracing::error!(target: "alt_server_telemetry", event = "storage.failed", trace_id, repository, segment, error = %error);
}
