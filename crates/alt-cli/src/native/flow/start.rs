//! The start of a flow topic: a branch off its base, switched to.

use super::super::*;

impl NativeRepo<'_> {
    /// Shared start path for any flow whose start = "branch <topic> off
    /// <base>, switch HEAD to topic". Single ref-tx, one op-log entry.
    /// `missing` is what it says where the base branch is not there.
    pub(super) fn flow_topic_start(
        &mut self,
        flow: &alt_flow::Flow,
        missing: &str,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let topic_ref = format!("refs/heads/{}", flow.branch);
        let base_ref = format!("refs/heads/{}", flow.base);
        self.ensure_flow_branch_free(&flow.branch)?;
        let base = self.store.refs.resolve(&base_ref)?.ok_or(missing)?;
        self.ensure_clean("flow start")?;
        // as git's `checkout -b` from a detached HEAD: what is left behind
        let current = self.head_branch()?;
        let detached_at = match current == self.head_ref {
            true => self.store.refs.resolve(&current)?,
            false => None,
        };

        let target = self.commit_entries(base)?;
        let old = index_entries(&self.index()?);

        let head_old = self.store.refs.get(&self.head_ref).cloned();
        let head_ref = self.head_ref.clone();
        self.commit_refs_checkout(
            "flow",
            &[
                RefChange {
                    name: topic_ref.clone(),
                    old: None,
                    new: Some(RefTarget::Oid(base)),
                },
                RefChange {
                    name: head_ref,
                    old: head_old,
                    new: Some(RefTarget::Symbolic(topic_ref.clone())),
                },
            ],
            &old,
            &target,
        )?;
        if !json {
            self.say_left_behind(detached_at, Some(base))?;
        }
        if json {
            use crate::json::Json;
            crate::json::emit(
                out,
                vec![
                    ("branch", Json::str(&flow.branch)),
                    ("base", Json::str(&flow.base)),
                    ("commit", Json::str(base.to_string())),
                ],
            )?;
        } else {
            writeln!(out, "Switched to a new branch '{}'", flow.branch)?;
        }
        Ok(())
    }
}
