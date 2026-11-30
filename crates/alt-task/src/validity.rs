use crate::{Artifact, Candidate, Evidence, Provenance, Record, Result, Termination};
use alt_input::reason;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, alt_json::ToJson, alt_json::FromJson)]
pub struct Validity {
    pub eligible: bool,
    pub reasons: Vec<String>,
}

/// Derive validity afresh, without rewriting the original receipt. A caller
/// must also verify task/request completion and target preconditions at the
/// integration transaction; this predicate grants no mutation capability.
pub fn evaluate(
    candidate: &Candidate,
    manifest: &alt_input::Manifest,
    evidence: &Evidence,
    current_manifest: &str,
    current_target: &BTreeMap<String, String>,
    mut verify: impl FnMut(&Artifact) -> Result<()>,
) -> Result<Validity> {
    candidate.validate()?;
    evidence.validate()?;
    let manifest_id = manifest.id()?;
    let mut reasons = Vec::new();
    if candidate.id()? != evidence.candidate {
        reasons.push(reason::CANDIDATE_MISMATCH.into());
    }
    if candidate.manifest != manifest_id || evidence.manifest != manifest_id {
        reasons.push(reason::MANIFEST_MISMATCH.into());
    }
    if current_manifest != manifest_id {
        reasons.push(reason::INPUTS_STALE.into());
    }
    if current_target != &candidate.target_expected {
        reasons.push(reason::TARGET_CHANGED.into());
    }
    if evidence.provenance != Provenance::Observed {
        reasons.push(reason::EXTERNAL_REPORT_UNOBSERVED.into());
    }
    if evidence.before.as_deref() != Some(&manifest_id) {
        reasons.push(reason::INPUT_BEFORE_MISMATCH_OR_UNKNOWN.into());
    }
    if evidence.after.as_deref() != Some(&manifest_id) {
        reasons.push(reason::INPUT_AFTER_MISMATCH_OR_UNKNOWN.into());
    }
    if evidence.actual_context != manifest.context {
        reasons.push(reason::EXECUTION_CONTEXT_MISMATCH.into());
    }
    reasons.extend(evidence.actual_context.uncertainty());
    if evidence.runner.is_empty() {
        reasons.push(reason::RUNNER_UNKNOWN.into());
    }
    if evidence.started_unix_ns == 0 || evidence.finished_unix_ns < evidence.started_unix_ns {
        reasons.push(reason::EXECUTION_TIMES_UNKNOWN.into());
    }
    match evidence.termination {
        Termination::Exit { code: 0 } => {}
        Termination::Exit { .. } => reasons.push(reason::VALIDATION_FAILED.into()),
        Termination::Signal { .. } => reasons.push(reason::TERMINATED_BY_SIGNAL.into()),
        Termination::Timeout => reasons.push(reason::TIMED_OUT.into()),
        Termination::Unknown => reasons.push(reason::EXIT_UNKNOWN.into()),
    }
    for (log, missing, corrupt) in [
        (
            &evidence.stdout,
            reason::STDOUT_MISSING,
            reason::STDOUT_CORRUPT_OR_MISSING,
        ),
        (
            &evidence.stderr,
            reason::STDERR_MISSING,
            reason::STDERR_CORRUPT_OR_MISSING,
        ),
    ] {
        match log {
            None => reasons.push(missing.into()),
            Some(log) if verify(log).is_err() => reasons.push(corrupt.into()),
            Some(_) => {}
        }
    }
    if evidence.binaries.is_empty() {
        reasons.push(reason::EXECUTED_BINARIES_MISSING.into());
    }
    for tool in &evidence.actual_context.tools {
        if evidence
            .binaries
            .get(&tool.name)
            .map(|artifact| artifact.blake3.as_str())
            != tool.binary_blake3.as_deref()
        {
            reasons.push(reason::of(reason::TOOL_BINARY_MISMATCH, &tool.name));
        }
    }
    for (name, artifact) in evidence.binaries.iter().chain(&evidence.artifacts) {
        if verify(artifact).is_err() {
            reasons.push(reason::of(reason::ARTIFACT_CORRUPT_OR_MISSING, name));
        }
    }
    reasons.sort();
    reasons.dedup();
    Ok(Validity {
        eligible: reasons.is_empty(),
        reasons,
    })
}
