//! Request bodies of the browser API.

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct Login {
    pub(super) login_name: String,
    pub(super) password: String,
}

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct Empty {}

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct DeviceDecision {
    pub(super) user_code: String,
    pub(super) allow: bool,
}

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct NewUser {
    pub(super) login_name: String,
    pub(super) display_name: String,
    pub(super) password: String,
    pub(super) administrator: bool,
}

/// the state an administrator puts an account in: active, read_only or disabled
#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct UserState {
    pub(super) state: String,
}

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct DisplayName {
    pub(super) display_name: String,
}

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct LoginName {
    pub(super) login_name: String,
}

/// A proof that the session is its account. `method` says by what: a password
/// now, and whatever else an account comes to sign in with later.
#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct Confirmation {
    pub(super) method: String,
    pub(super) password: String,
}

/// The password it has is given where the session did not prove to be its
/// account a while ago.
#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct NewPassword {
    #[json(default)]
    pub(super) current_password: Option<String>,
    pub(super) new_password: String,
}

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct Address {
    pub(super) email: String,
}

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct RemovedAddress {
    pub(super) email: String,
    /// let the address go, for whoever verifies it next
    pub(super) release: bool,
}

/// the address an account shows to everyone, or none
#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct PublicAddress {
    pub(super) email: Option<String>,
}

#[derive(alt_json::FromJson)]
#[json(deny_unknown_fields)]
pub(super) struct AddressAttributesCommits {
    pub(super) email: String,
    pub(super) attributes_commits: bool,
}

#[cfg(test)]
mod json_tests {
    use alt_json_testkit::fixtures::verify_reader;

    use super::*;

    #[test]
    fn recorded_verdicts() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/json");
        verify_reader::<Login>(dir, "web-Login");
        verify_reader::<Empty>(dir, "web-Empty");
        verify_reader::<DeviceDecision>(dir, "web-DeviceDecision");
        verify_reader::<NewUser>(dir, "web-NewUser");
        verify_reader::<UserState>(dir, "web-UserState");
        verify_reader::<DisplayName>(dir, "web-DisplayName");
        verify_reader::<LoginName>(dir, "web-LoginName");
        verify_reader::<Confirmation>(dir, "web-Confirmation");
        verify_reader::<NewPassword>(dir, "web-NewPassword");
        verify_reader::<Address>(dir, "web-Address");
        verify_reader::<RemovedAddress>(dir, "web-RemovedAddress");
        verify_reader::<PublicAddress>(dir, "web-PublicAddress");
        verify_reader::<AddressAttributesCommits>(dir, "web-AddressAttributesCommits");
    }
}
