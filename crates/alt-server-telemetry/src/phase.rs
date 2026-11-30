//! One phase of the work of a request, observed from its start to wherever it ends.
use crate::{Outcome, Phase, Trace};
use std::time::Instant;

pub struct PhaseGuard {
    trace: Option<Trace>,
    phase: Phase,
    start: Instant,
    outcome: Outcome,
    bytes: u64,
}
impl PhaseGuard {
    pub(crate) fn of(trace: Option<Trace>, phase: Phase) -> Self {
        Self {
            trace,
            phase,
            start: Instant::now(),
            outcome: Outcome::Interrupted,
            bytes: 0,
        }
    }
    pub fn current(phase: Phase) -> Self {
        Self::of(Trace::current(), phase)
    }
    pub fn add_bytes(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_add(bytes);
    }
    pub fn finish(mut self, outcome: Outcome) {
        self.outcome = outcome;
    }
}
impl Drop for PhaseGuard {
    fn drop(&mut self) {
        if let Some(trace) = &self.trace {
            let elapsed = self.start.elapsed().as_secs_f64();
            let labels = [self.phase.as_str(), self.outcome.as_str()];
            trace
                .0
                .metrics
                .phases
                .with_label_values(&labels)
                .observe(elapsed);
            trace.0.metrics.outcomes.with_label_values(&labels).inc();
            trace
                .0
                .metrics
                .work_bytes
                .with_label_values(&[self.phase.as_str()])
                .inc_by(self.bytes);
            trace.event(
                "work.ended",
                self.phase.as_str(),
                self.outcome.as_str(),
                0,
                self.bytes,
                elapsed,
            );
        }
    }
}
