//! What a repository holds the updates of its refs to.
use crate::Result;
use alt_remote_protocol::authorization::RefSelector;

#[derive(Clone, Debug, alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub struct RefPolicy {
    pub refs: RefSelector,
    pub allow_force: bool,
    pub allow_delete: bool,
    pub require_review: bool,
    /// every commit a push to these refs brings is committed with a verified
    /// address of the account that pushes
    #[json(default, skip_serializing_if = "is_off")]
    pub committer_is_pusher: bool,
    /// no commit or tag a push to these refs brings is signed with an address
    /// an account holds and does not show
    #[json(default, skip_serializing_if = "is_off")]
    pub no_private_addresses: bool,
}
fn is_off(rule: &bool) -> bool {
    !rule
}
impl RefPolicy {
    /// a policy over `refs` that allows no forced update and no deletion, asks
    /// for no review and sets no rule
    pub fn over(refs: RefSelector) -> Self {
        Self {
            refs,
            allow_force: false,
            allow_delete: false,
            require_review: false,
            committer_is_pusher: false,
            no_private_addresses: false,
        }
    }
    pub fn validate(&self) -> Result<()> {
        Ok(self.refs.validate()?)
    }
}
