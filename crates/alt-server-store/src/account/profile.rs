//! What an account shows of itself to whoever is signed in to the instance.
use super::login_name;
use crate::store::{credential_row, instance};
use crate::{Credential, Result, Store};

/// An account as everyone who reads the instance is shown it. No address is in
/// it but the one the account chose to show.
#[derive(Clone, Debug, PartialEq, Eq, alt_json::ToJson)]
pub struct Profile {
    pub id: String,
    pub login_name: String,
    pub display_name: String,
    pub kind: String,
    pub public_email: Option<String>,
    /// the account does not act: it is disabled, was merged into another or closed
    pub disabled: bool,
}

const SHOWN: &str = concat!(
    "SELECT a.id,n.name,p.display_name,a.kind,(SELECT m.email FROM alt_account_emails m WHERE m.account=a.id AND m.is_public),",
    super::gone!(),
    " FROM alt_accounts a JOIN alt_names n ON n.account=a.id AND n.retired_at IS NULL JOIN alt_account_profiles p ON p.account=a.id WHERE a.id=CASE WHEN $1 LIKE 'acct\\_%' THEN $1 ELSE (SELECT o.account FROM alt_names o WHERE o.name=$1) END"
);

impl Store {
    /// The account of the id `reference`, or the one that goes or went by the
    /// login name `reference`: a name an account gave up still leads to it.
    /// None where there is no such account. An account that does not act is
    /// shown by its names and without the address it showed.
    pub fn profile(&mut self, credential: &Credential, reference: &str) -> Result<Option<Profile>> {
        if !reference.starts_with("acct_") {
            login_name(reference)?;
        }
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        credential_row(&mut tx, &self.spec, credential)?;
        let found = tx.query_opt(SHOWN, &[&reference])?;
        tx.commit()?;
        Ok(found.map(|row| {
            let disabled: bool = row.get(5);
            Profile {
                id: row.get(0),
                login_name: row.get(1),
                display_name: row.get(2),
                kind: row.get(3),
                public_email: row.get::<_, Option<String>>(4).filter(|_| !disabled),
                disabled,
            }
        }))
    }
    /// What the account `credential` acts as shows of itself, for whoever has
    /// the credential to commit as; none where it acts as an actor without an account.
    pub fn public_identity(
        &mut self,
        credential: &Credential,
    ) -> Result<Option<alt_remote_protocol::PublicIdentity>> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let actor: String = credential_row(&mut tx, &self.spec, credential)?.get(0);
        let own = "SELECT n.name,p.display_name,(SELECT m.email FROM alt_account_emails m WHERE m.account=a.id AND m.is_public) FROM alt_accounts a JOIN alt_names n ON n.account=a.id AND n.retired_at IS NULL JOIN alt_account_profiles p ON p.account=a.id WHERE a.actor_id=$1";
        let found = tx.query_opt(own, &[&actor])?;
        tx.commit()?;
        Ok(found.map(|row| alt_remote_protocol::PublicIdentity {
            login_name: row.get(0),
            name: row.get(1),
            email: row.get(2),
        }))
    }
}
