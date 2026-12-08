//! The branches the flow model protects: `develop` and the production
//! branch take commits through `alt flow` alone.

use super::*;

impl NativeRepo<'_> {
    /// The git-flow model for this repository: its production branch is
    /// whichever of `master` / `main` exists (see `BranchModel::for_repo`).
    pub(super) fn flow_model(&self) -> alt_flow::BranchModel {
        alt_flow::BranchModel::for_repo(|b| {
            self.store_refs_get(&format!("refs/heads/{b}")).is_some()
        })
    }

    /// Whether the branch `short` is one the flow model protects: the
    /// production branch or `develop`, once flow is set up, which the
    /// presence of `develop` tells. A repository with its first branch
    /// alone is not there yet.
    pub(super) fn protects(&self, short: &str) -> Res<bool> {
        let model = self.flow_model();
        let develop = format!("refs/heads/{}", model.develop);
        let protected = short == model.main || short == model.develop;
        Ok(protected && self.store.refs.resolve(&develop)?.is_some())
    }

    /// Whether the caller's `ALT_PROTECTED_OVERRIDE` lets this command
    /// past a protection that holds; every ref transaction the command
    /// goes on to make says so in the log.
    pub(super) fn passes_protection(&self) -> bool {
        if self.id.protected_override {
            self.passed_protection.set(true);
        }
        self.id.protected_override
    }

    /// Refuse `verb` on a protected branch (`main` / `develop` from the
    /// flow model). Topic branches (`feature/<x>`, `release/<x>`,
    /// `hotfix/<x>`) pass through; so does an unborn HEAD (the very
    /// first commit before any flow exists, or a brand-new init that
    /// hasn't run `alt flow init` yet).
    ///
    /// This is the central piece of alt's "one collaboration model"
    /// stance — AI agents and humans both should never have to choose
    /// between competing workflows. `git-flow` is *the* model: code
    /// goes through topic branches, never directly into `main` or
    /// `develop`. The escape hatch is `ALT_PROTECTED_OVERRIDE=1` for
    /// the few legitimate emergencies (recovery, in-tree tooling
    /// work, etc.); the env var is deliberately not a CLI flag so it
    /// doesn't end up in a help-page menu that AIs might be tempted
    /// to wander into.
    pub(super) fn ensure_topic_branch_or_unborn(&self, verb: &str) -> Res<()> {
        let head_ref = match self.head_branch() {
            Ok(head_ref) => head_ref,
            Err(_) if self.id.protected_override => return Ok(()),
            Err(unread) => return Err(unread),
        };
        // detached / non-branch HEAD: let the lower layers complain
        let Some(short) = head_ref.strip_prefix("refs/heads/") else {
            return Ok(());
        };
        // an unborn protected branch (rare; would mean flow init ran but
        // pointed HEAD elsewhere) stays accessible for the first commit
        let open = !self.protects(short)? || self.store.refs.resolve(&head_ref)?.is_none();
        if open || self.passes_protection() {
            return Ok(());
        }
        let model = self.flow_model();
        let (prefix, flow_kind) = if short == model.main {
            (&model.hotfix_prefix, "hotfix")
        } else {
            (&model.feature_prefix, "feature")
        };
        Err(crate::machine::Failure::refusal(
            "precondition_failed",
            format!(
                "refusing to {verb} directly on protected branch '{short}'.\n\
             alt's collaboration model is git-flow; topic branches are how work merges \
             back. To carry your staged changes onto a topic branch right now:\n\
             \n\
             \x20 alt switch -c {prefix}<name>\n\
             \n\
             Or formally via flow (requires a clean index first):\n\
             \x20 alt flow {flow_kind} start <name>\n\
             \n\
             (override with ALT_PROTECTED_OVERRIDE=1 only for emergency recovery — \
             not for normal work.)"
            ),
        )
        .into())
    }
}
