//! `alt operation abandon`, and the checkout that is given up where it is
//! no part of a step.
//!
//! A switch or a reset is one ref transaction with the intent of its
//! checkout, or that intent alone. One that cannot be finished is taken
//! back by a checkout of its own: the refs it moved are moved back and
//! each file it wrote is put as it found it. The record that completes
//! the first one then closes it, for an older alt as for this one, and a
//! record that it was abandoned follows, which an undo stops at.

use crate::native::checkout_files::names_control_directory;
use crate::native::checkout_recovery::{
    COMPLETE_CHECKOUT, CheckoutDone, CheckoutIntent, PREPARE_CHECKOUT,
};
use crate::native::notes::notes_moved;
use crate::native::recovery::{RefContext, RefEffects, canonical_index, decode};
use crate::native::*;

use super::super::recover::Told;
use super::super::{net_refs, read};
use super::refusal;

/// What the record that closes a checkout is written as where the
/// checkout was given up.
const GIVEN_UP: &str = "abandon";

const NOTHING: &str = "the operation is no part of an interrupted merge, cherry-pick, revert or \
                       rebase command of this workspace, and no checkout that was cut short: \
                       there is nothing to give up";

impl NativeRepo<'_> {
    /// What the log tells of `op` where it is a checkout outside a step:
    /// the refs it moved, and its intent.
    fn told_by(&self, op: &alt_oplog::Op) -> Res<Option<Told>> {
        let (refs, checkout) = match op.payload.first() {
            Some(&PREPARE_CHECKOUT) => (Vec::new(), self.checkout_recorded(&op.payload)?),
            Some(&alt_refs::PAYLOAD_REF_TX) => {
                let tx = alt_refs::parse_tx(&op.payload)?.ok_or("not a ref operation")?;
                let context = tx.context.ok_or("missing recovery scope")?;
                let context: RefContext = alt_json::from_slice(&context)?;
                match context.checkout {
                    Some(checkout) => (tx.changes, checkout),
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        Ok((!self.is_guard(&checkout)?).then(|| Told {
            refs,
            checkouts: vec![checkout],
            ..Told::default()
        }))
    }

    /// Whether every ref the checkout moved is where it found it: it was
    /// given up before, as far as its refs.
    fn refs_are_back(&self, told: &Told) -> Res<bool> {
        for moved in net_refs(&told.refs) {
            if self.store.refs.get(&moved.name) != read(&moved.old)?.as_ref() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Gives up the checkout `op` prepared outside a step, of which the
    /// log tells `told`: the workspace is as before its command. What
    /// was left as it is because asked to `keep` it.
    fn abandon_checkout(&mut self, op: &alt_oplog::Op, told: Told, keep: bool) -> Res<Vec<String>> {
        let (checkout, kept) = self.checkout_back(&told, op.id, keep)?;
        let back = match checkout {
            Some(back) => back,
            // the log is to say what index the workspace is left with
            // where nothing is put back as well
            None => {
                let index = canonical_index(self.index()?, self.store.algo()?);
                let index = self.snapshot(&index)?;
                CheckoutIntent {
                    request_id: self.request_id.map(|id| crate::machine::hex(&id)),
                    index_before: index.clone(),
                    index_after: index,
                    files: Vec::new(),
                    ..told.checkouts[0].clone()
                }
            }
        };
        let prepared = match self.refs_are_back(&told)? {
            true => self.record_checkout("recover", &back)?,
            false => {
                let mut refs = self.refs_back(&told)?;
                self.checkout_intent = Some(back.clone());
                // on top of the note another workspace put on the tip meanwhile
                let moved = loop {
                    match self.commit_refs_gated("recover", &refs, None, RefEffects::RefsOnly) {
                        Err(e) if notes_moved(&*e) => refs = self.refs_back(&told)?,
                        moved => break moved,
                    }
                };
                self.checkout_intent = None;
                moved?
            }
        };
        self.apply_prepared_checkout(prepared, &back)?;
        self.leave_no_directory(&told)?;
        self.record_checkout_done(GIVEN_UP, op.id)?;
        crash_point!("checkout-abandoned:before");
        self.record_abandoned(op.id)?;
        Ok(kept)
    }

    /// Whether the checkout `op`, which the log says is complete, was
    /// given up by a command that was cut short before the log said so:
    /// the record that closes it is the one a giving up writes. One that
    /// was finished after all, whatever was begun to take it back, is
    /// closed by what finished it.
    fn given_up_unsaid(&self, op: &alt_oplog::Op) -> Res<bool> {
        let ops = self.store.refs.oplog().ops()?;
        let at = ops.iter().position(|known| known.id == op.id);
        for later in &ops[at.ok_or("operation not found")? + 1..] {
            if later.payload.first() != Some(&COMPLETE_CHECKOUT) {
                continue;
            }
            let done: CheckoutDone = decode(&later.payload, COMPLETE_CHECKOUT)?;
            if done.prepared == op.id.to_string() {
                let (_, verb) = crate::native::identity::Principal::parse_actor(&later.actor);
                return Ok(verb == GIVEN_UP);
            }
        }
        Ok(false)
    }

    /// Gives up the checkout `op` prepared outside any step, or says of
    /// one given up before that it was; refused where `op` is neither.
    fn abandon_lone(&mut self, op: &alt_oplog::Op, keep: bool) -> Res<Vec<String>> {
        let (workspace, complete, _) = self.operation_info(op)?;
        let own = workspace.as_ref() == Some(&self.workspace_identity()?);
        let told = match own {
            true => self.told_by(op)?,
            false => None,
        };
        let told = told.ok_or_else(|| refusal(NOTHING))?;
        if !complete {
            self.ensure_last_waiting(op)?;
            return self.abandon_checkout(op, told, keep);
        }
        if self.abandoned(op)? || !self.given_up_unsaid(op)? {
            return Err(refusal(NOTHING));
        }
        self.record_abandoned(op.id)?;
        Ok(Vec::new())
    }

    /// Removes the directories that were made for the paths the checkouts
    /// `told` of brought and that hold nothing now that those are taken
    /// back, as a checkout does that removes a file: one that was there
    /// before and held nothing goes with them.
    pub(super) fn leave_no_directory(&self, told: &Told) -> Res<()> {
        let brought = told.checkouts.iter().flat_map(|c| &c.files);
        for change in brought.filter(|change| change.before.is_none()) {
            if change
                .path
                .split(|b| *b == b'/')
                .any(names_control_directory)
            {
                continue;
            }
            // only directories of the working tree itself: what a symlink
            // above the path leads to is none of the checkout's
            if self.steps_above(&change.path)? != Ok(true) {
                continue;
            }
            let at = self.abs(&BString::from(change.path.clone()))?;
            self.prune_empty_dirs(at.parent());
        }
        Ok(())
    }

    /// Refuses to give `op` up while an operation of this workspace begun
    /// after it waits: that one is the checkout that takes `op` back, cut
    /// short, and what it began is finished first.
    fn ensure_last_waiting(&self, op: &alt_oplog::Op) -> Res<()> {
        let own = self.workspace_identity()?;
        let ops = self.store.refs.oplog().ops()?;
        let at = ops.iter().position(|known| known.id == op.id);
        for later in &ops[at.ok_or("operation not found")? + 1..] {
            let (workspace, complete, _) = self.operation_info(later)?;
            if workspace.as_ref() == Some(&own) && !complete {
                let id = later.id;
                return Err(refusal(format!(
                    "operation {id} was begun after it and waits to be finished: run `alt \
                     operation recover {id}` first"
                )));
            }
        }
        Ok(())
    }

    /// Says, where the checkout `op` prepared outside a step could not be
    /// finished because of `why`, how it is given up instead.
    pub(in crate::native) fn or_give_up(
        &self,
        op: &alt_oplog::Op,
        why: Box<dyn std::error::Error>,
    ) -> Box<dyn std::error::Error> {
        if !matches!(self.told_by(op), Ok(Some(_))) {
            return why;
        }
        let id = op.id;
        let hint = format!(
            "hint: `alt operation abandon {id}` gives the operation up: the workspace is put \
             back as it was before the command\n"
        );
        match crate::diagnostics::emit(hint.as_bytes()) {
            Ok(()) => why,
            Err(e) => e.into(),
        }
    }

    /// `alt operation abandon <id> [--keep-changes]`: gives up the step
    /// that was cut short and `id` is a record of, or the checkout `id`
    /// prepared outside any step.
    pub fn operation_abandon(
        &mut self,
        id: &str,
        keep: bool,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        self.ensure_may_recover()?;
        let op = self.operation_by_id(id)?;
        let open = self.last_step_mark()?.filter(|(_, _, closed)| !closed);
        let (given_up, kept) = match open {
            Some((begun, mark, _)) => {
                let workspace = self.operation_info(&op)?.0;
                let ops = self.store.refs.oplog().ops()?;
                let at = |id: OpId| ops.iter().position(|known| known.id == id);
                if workspace.as_ref() != Some(&mark.workspace) || at(op.id) < at(begun.id) {
                    return Err(refusal(NOTHING));
                }
                (begun.id, self.abandon_open_step(keep)?.1)
            }
            None => (op.id, self.abandon_lone(&op, keep)?),
        };
        if json {
            use crate::json::Json;
            let fields = vec![
                ("operation_id", Json::str(given_up.to_string())),
                ("abandoned", Json::Bool(true)),
                ("kept", Json::Array(kept.iter().map(Json::str).collect())),
            ];
            return Ok(crate::json::emit(out, fields)?);
        }
        let but = match kept.is_empty() {
            true => String::new(),
            false => format!(
                ", but for what was changed since and is left as it is: {}",
                kept.join(", ")
            ),
        };
        let said = "given up: the workspace is as it was before the command";
        Ok(writeln!(out, "{given_up} {said}{but}")?)
    }
}
