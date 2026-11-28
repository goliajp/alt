//! What the server of a saved credential says of whoever the credential is.
use super::{Res, read_credential, refused, transport};
use alt_remote_protocol::login::SavedCredential;
use std::path::Path;

/// The origin of the credential in `path`, and what its account shows of
/// itself there; none where the credential is of an actor without an account.
pub fn public_identity(path: &Path) -> Res<(String, Option<alt_remote_protocol::PublicIdentity>)> {
    let value = read_credential(path)?;
    let identity = transport(&value)?.identity()?;
    Ok((value.origin, identity))
}
pub(super) fn inspect(value: &SavedCredential) -> Res<()> {
    let client = transport(value)?;
    let capability = client.capabilities()?;
    let principal = client.principal()?;
    if capability.capabilities.installation_id != value.installation_id
        || capability.receipt_public_key != value.receipt_public_key
        || principal.actor_id != value.principal.actor_id
        || principal.attribution != value.principal.attribution
    {
        return Err(refused(
            "server installation or principal differs from the saved credential",
        ));
    }
    Ok(())
}
