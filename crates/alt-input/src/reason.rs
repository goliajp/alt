//! Why evidence does not count, or is not known to: the words such reasons
//! are told by. A reason about one thing is its word, a colon and the name
//! of the thing. Whoever shows a reason has words for each of these.

macro_rules! reasons {
    ($($name:ident = $word:literal,)*) => {
        $(pub const $name: &str = $word;)*
        /// the word of every reason
        pub const ALL: &[&str] = &[$($word),*];
    };
}
reasons! {
    ARTIFACT_CORRUPT_OR_MISSING = "artifact_corrupt_or_missing",
    ATTACHMENTS_OMITTED = "attachments_omitted",
    CANDIDATE_MISMATCH = "candidate_mismatch",
    COLLECTOR_NOT_TRUSTED = "collector_not_trusted",
    CREATION_COMPLETION_UNKNOWN = "creation_completion_unknown",
    ENVIRONMENT_INCOMPLETE = "environment_incomplete",
    EXECUTED_BINARIES_MISSING = "executed_binaries_missing",
    EXECUTION_CONTEXT_MISMATCH = "execution_context_mismatch",
    EXECUTION_TIMES_UNKNOWN = "execution_times_unknown",
    EXIT_UNKNOWN = "exit_unknown",
    EXTERNAL_REPORT_UNOBSERVED = "external_report_unobserved",
    EXTERNAL_UNKNOWN = "external_unknown",
    INPUT_AFTER_MISMATCH_OR_UNKNOWN = "input_after_mismatch_or_unknown",
    INPUT_BEFORE_MISMATCH_OR_UNKNOWN = "input_before_mismatch_or_unknown",
    INPUTS_STALE = "inputs_stale",
    MANIFEST_MISMATCH = "manifest_mismatch",
    RUNNER_UNKNOWN = "runner_unknown",
    STDERR_CORRUPT_OR_MISSING = "stderr_corrupt_or_missing",
    STDERR_MISSING = "stderr_missing",
    STDOUT_CORRUPT_OR_MISSING = "stdout_corrupt_or_missing",
    STDOUT_MISSING = "stdout_missing",
    TARGET_CHANGED = "target_changed",
    TERMINATED_BY_SIGNAL = "terminated_by_signal",
    TIMED_OUT = "timed_out",
    TOOL_BINARY_MISMATCH = "tool_binary_mismatch",
    TOOL_UNKNOWN = "tool_unknown",
    TOOLS_MISSING = "tools_missing",
    VALIDATION_FAILED = "validation_failed",
}

/// the reason `word` about `thing`
pub fn of(word: &str, thing: &str) -> String {
    format!("{word}:{thing}")
}
