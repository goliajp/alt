//! What a ref transaction says of itself in the log.

use super::super::*;
use super::WorkspaceIdentity;

/// Recovery semantics are written by the operation, never inferred from an
/// actor label or from the absence of a checkout in historical records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, alt_json::ToJson, alt_json::FromJson)]
#[json(rename_all = "snake_case")]
pub(in crate::native) enum RefEffects {
    #[default]
    Unknown,
    RefsOnly,
    Checkout,
}

#[derive(alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(in crate::native) struct RefContext {
    pub version: u32,
    #[json(default)]
    pub effects: RefEffects,
    pub workspace: WorkspaceIdentity,
    pub inverse_of: Option<String>,
    #[json(default)]
    pub checkout: Option<checkout_recovery::CheckoutIntent>,
    #[json(default)]
    pub request_id: Option<String>,
    /// what a checkout that leaves HEAD at a commit was asked to go to,
    /// as git logs it: the name typed for the commit
    #[json(default, skip_serializing_if = "Option::is_none")]
    pub head_to: Option<String>,
}
