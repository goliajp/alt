//! What a server wrote to its log.
use super::*;

/// The log of a server that is stopped: as it was written, and its lines.
pub(super) struct Log(String, Vec<Value>);

impl Log {
    pub(super) fn of(mut server: ObservedServer) -> Self {
        server.stop();
        let log = std::fs::read_to_string(&server.log).unwrap();
        let lines = (log.lines())
            .filter_map(|line| alt_json::from_str(line).ok())
            .collect();
        Self(log, lines)
    }

    /// the lines of `event`
    pub(super) fn of_event(&self, event: &str) -> Vec<&Value> {
        let lines = self.1.iter();
        lines
            .filter(|line| line["fields"]["event"] == event)
            .collect()
    }

    /// The one line of `event`: of the repository, and of the one request
    /// that found what it tells of.
    pub(super) fn one(&self, event: &str) -> &Value {
        let log = &self.0;
        let told = self.of_event(event);
        assert_eq!(told.len(), 1, "{log}");
        let fields = &told[0]["fields"];
        assert_eq!(fields["repository"], "repository", "{log}");
        let ended = self.of_event("response.ended");
        let found = |ended: &&&Value| ended["fields"]["trace_id"] == fields["trace_id"];
        assert_eq!(ended.iter().filter(found).count(), 1, "{log}");
        told[0]
    }
}
