//! Write-ahead file/index materialization. A crash leaves an explicit pending
//! intent, with immutable before/after snapshots, rather than an unlogged tree.

use super::*;
use recovery::{WorkspaceIdentity, canonical_index, decode, durable_write, encode, hash};

mod finish;
mod hollow;
mod inverse;
mod prestate;

pub(super) const PREPARE_CHECKOUT: u8 = 0x32;
pub(super) const COMPLETE_CHECKOUT: u8 = 0x33;

#[derive(Clone, Debug, PartialEq, Eq, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct FileState {
    pub(super) mode: u32,
    pub(super) contents: String,
}

/// The mode of a directory that holds nothing, where a change is of one:
/// a directory a command moves by name goes with those it holds.
pub(super) const EMPTY_DIRECTORY: u32 = 0o040000;

#[derive(Clone, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct FileChange {
    pub(super) path: Vec<u8>,
    pub(super) before: Option<FileState>,
    pub(super) after: Option<FileState>,
}

#[derive(Clone, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct CheckoutIntent {
    pub(super) version: u32,
    pub(super) workspace: WorkspaceIdentity,
    #[json(default)]
    pub(super) request_id: Option<String>,
    pub(super) index_before: String,
    pub(super) index_after: String,
    pub(super) files: Vec<FileChange>,
}

/// A complete tracked prestate for a multi-step operation such as rebase.
/// Stored by content identity so a restarted command cannot invent a prestate.
#[derive(alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
struct WorkspaceSnapshot {
    version: u32,
    workspace: WorkspaceIdentity,
    index: String,
    files: Vec<(Vec<u8>, Option<FileState>)>,
}

#[derive(Clone, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct CheckoutDone {
    pub(super) version: u32,
    pub(super) prepared: String,
    #[json(default)]
    request_id: Option<String>,
}

impl NativeRepo<'_> {
    pub(crate) fn begin_workspace_write(&mut self) -> Res<()> {
        self.ensure_writable("write")?;
        self.lock_workspace()?;
        self.ensure_no_pending_recovery()
    }

    /// Fails where `ops` hold a checkout of the workspace `identity` that
    /// nothing among them completed.
    pub(super) fn ensure_none_pending(
        &self,
        ops: &[alt_oplog::Op],
        identity: &WorkspaceIdentity,
    ) -> Res<()> {
        let mut completed = std::collections::HashSet::new();
        for op in ops.iter().rev() {
            match op.payload.first() {
                Some(&COMPLETE_CHECKOUT) => {
                    let done: CheckoutDone = decode(&op.payload, COMPLETE_CHECKOUT)?;
                    if done.version != 1 {
                        return Err(crate::machine::Failure::refusal(
                            "unsupported_record",
                            "unsupported checkout completion",
                        )
                        .into());
                    }
                    completed.insert(done.prepared);
                }
                Some(&PREPARE_CHECKOUT) => {
                    let pending: CheckoutIntent = decode(&op.payload, PREPARE_CHECKOUT)?;
                    if pending.version != 1 {
                        return Err(crate::machine::Failure::refusal(
                            "unsupported_record",
                            "unsupported checkout intent",
                        )
                        .into());
                    }
                    // the guard of a step is closed by the recovery of the
                    // step, or this command holds it
                    if !self.is_guard(&pending)?
                        && pending.workspace == *identity
                        && !completed.contains(&op.id.to_string())
                    {
                        return Err(crate::machine::Failure::pending(op.id, format!("operation {} has an incomplete checkout; recovery required (outcome unknown)", op.id)).into());
                    }
                }
                Some(&alt_refs::PAYLOAD_REF_TX) => {
                    if let Some(tx) = alt_refs::parse_tx(&op.payload)?
                        && let Some(context) = tx.context
                    {
                        let context: recovery::RefContext = alt_json::from_slice(&context)?;
                        if context.workspace == *identity
                            && context.checkout.is_some()
                            && !completed.contains(&op.id.to_string())
                        {
                            return Err(crate::machine::Failure::pending(op.id, format!("operation {} has an incomplete ref recovery; recovery required (outcome unknown)", op.id)).into());
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Everything that refuses the checkout from `old` to `target`
    /// before a file is written, a ref moved or anything else kept of
    /// the command, under the lock of the workspace, which the command
    /// holds from here on: what the checkout is to do, worked out.
    pub(super) fn looked_checkout(
        &mut self,
        old: &[WorkEntry],
        target: &[WorkEntry],
    ) -> Res<CheckoutIntent> {
        self.lock_workspace()?;
        self.ensure_no_pending_recovery()?;
        self.preflight_checkout(old, target)?;
        let intent = self.prepare_checkout(old, target)?;
        self.ensure_directories_replaceable(&intent)?;
        Ok(intent)
    }

    pub(super) fn recoverable_checkout(
        &mut self,
        old: &[WorkEntry],
        target: &[WorkEntry],
    ) -> Res<()> {
        let intent = self.looked_checkout(old, target)?;
        self.record_and_checkout(intent)
    }

    /// Does what `intent` tells, its intent in the log first; nothing
    /// where it changes nothing.
    pub(super) fn record_and_checkout(&mut self, intent: CheckoutIntent) -> Res<()> {
        if intent.files.is_empty() && intent.index_before == intent.index_after {
            return Ok(());
        }
        let prepared = self.record_checkout("checkout", &intent)?;
        self.apply_prepared_checkout(prepared, &intent)
    }

    /// Writes the intent of a checkout to the log, refused before that
    /// where a directory in its way holds what it does not remove.
    pub(super) fn record_checkout(&mut self, verb: &str, intent: &CheckoutIntent) -> Res<OpId> {
        self.ensure_directories_replaceable(intent)?;
        self.step_effect()?;
        let payload = self.checkout_record(intent)?;
        crash_point!("checkout-intent:before");
        let actor = self.id.actor(verb);
        let prepared = self.store.refs.record_op(&actor, now_ms(), &payload)?;
        crash_point!("checkout-intent:after");
        self.step_effected();
        self.step_unfinished(true);
        Ok(prepared)
    }

    pub(super) fn apply_prepared_checkout(
        &mut self,
        prepared: OpId,
        intent: &CheckoutIntent,
    ) -> Res<()> {
        self.store.odb.flush()?;
        self.store.sink()?.fsync_all()?;
        // Validate the entire affected set before the first file replacement.
        let paths: std::collections::HashSet<&[u8]> =
            intent.files.iter().map(|c| c.path.as_slice()).collect();
        for change in &intent.files {
            if self.observed_among(&paths, change)? != change.before {
                return Err(crate::machine::Failure::refusal(
                    "precondition_failed",
                    "checkout precondition changed after preparation",
                )
                .into());
            }
        }
        if hash(&canonical_index(self.index()?, self.store.algo()?)) != intent.index_before {
            return Err(crate::machine::Failure::refusal(
                "precondition_failed",
                "checkout index changed after preparation",
            )
            .into());
        }
        self.ensure_directories_replaceable(intent)?;
        let modes = self.keep_modes(intent, intent.files.iter())?;
        self.step_checkout(intent);
        // a state file that holds with this checkout is there before its files
        self.apply_state(false)?;
        let index = self.index()?;
        let had: std::collections::HashSet<&[u8]> =
            index.entries.iter().map(|e| e.path.as_slice()).collect();
        self.apply_changes(intent.files.iter(), &modes, &|path| had.contains(path))?;
        let index = self.read_snapshot(&intent.index_after)?;
        crash_point!("checkout-index:before");
        durable_write(&self.index_path, &index)?;
        self.snapshot_checked_out(&index, &intent.files)?;
        crash_point!("checkout-done:before");
        self.record_checkout_done("checkout", prepared)?;
        self.forget_moved_before(intent)?;
        self.step_unfinished(false);
        Ok(())
    }

    /// The record that closes the checkout `prepared` is the intent of.
    pub(super) fn checkout_done(&self, prepared: OpId) -> Res<Vec<u8>> {
        let done = CheckoutDone {
            version: 1,
            prepared: prepared.to_string(),
            request_id: self.request_id.map(|id| crate::machine::hex(&id)),
        };
        encode(COMPLETE_CHECKOUT, &done)
    }

    pub(super) fn record_checkout_done(&mut self, verb: &str, prepared: OpId) -> Res<()> {
        let payload = self.checkout_done(prepared)?;
        let actor = self.id.actor(verb);
        self.store.refs.record_op(&actor, now_ms(), &payload)?;
        Ok(())
    }
}

#[cfg(test)]
mod json_tests {
    use super::*;
    alt_json_testkit::module_fixture_tests!("native-checkout_recovery"; FileState, FileChange, CheckoutIntent, WorkspaceSnapshot, CheckoutDone);
    alt_json_testkit::module_read_tests!("state-checkout"; CheckoutDone: CheckoutDone, WorkspaceSnapshot: WorkspaceSnapshot);
}
