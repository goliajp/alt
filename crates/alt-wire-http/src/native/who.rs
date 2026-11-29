//! What a service says of itself and of whoever a credential is.
use super::{Result, Transport, digest, id};
use alt_remote_protocol::*;

impl Transport {
    pub fn capabilities(&self) -> Result<CapabilityResponse> {
        let value: CapabilityResponse = self.json("GET", "/v1/capabilities", b"", None)?;
        value.capabilities.negotiate(VERSION, VERSION)?;
        digest(&value.receipt_public_key)?;
        Ok(value)
    }
    pub fn principal(&self) -> Result<PrincipalInfo> {
        let value: PrincipalInfo = self.json("GET", "/v1/principal", b"", None)?;
        id(&value.actor_id)?;
        Ok(value)
    }
    /// what the account of the credential shows of itself, where it has one
    pub fn identity(&self) -> Result<Option<PublicIdentity>> {
        let value: PublicIdentityResponse = self.json("GET", "/v1/identity", b"", None)?;
        Ok(value.identity)
    }
}
