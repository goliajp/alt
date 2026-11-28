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
    /// the command was let past the protection of a flow branch by the
    /// caller's override; written only where it was
    #[json(default, skip_serializing_if = "is_false")]
    pub protected_override: bool,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}
