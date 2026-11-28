//! What an administrator is shown of the accounts of the instance: each with
//! its primary address, and the addresses that wait to be verified.
use super::{Authority, doer};
use crate::store::{instance, integer, unsigned};
use crate::{Error, Result, Store};

/// an account as an administrator is shown it
#[derive(Clone, Debug, alt_json::ToJson)]
pub struct AdministeredAccount {
    pub id: String,
    pub actor_id: String,
    pub login_name: String,
    pub display_name: String,
    pub kind: String,
    pub state: String,
    pub administrator: bool,
    /// told to administrators and to nobody else but the account itself
    pub primary_email: Option<String>,
    pub public_email: Option<String>,
}

/// an address an account added that nobody verified yet
#[derive(Clone, Debug, alt_json::ToJson)]
pub struct UnverifiedEmail {
    pub account: String,
    pub login_name: String,
    pub display_name: String,
    pub email: String,
    pub added_at_unix_ms: String,
}

impl Store {
    /// A page of up to `limit` accounts after the id `after`, and the id to
    /// ask for the next page after, where another follows.
    pub fn administered_accounts(
        &mut self,
        by: Authority<'_>,
        after: &str,
        limit: usize,
    ) -> Result<(Vec<AdministeredAccount>, Option<String>)> {
        if limit == 0 || limit > 100 || after.len() > 128 {
            return Err(Error::Limit("account page"));
        }
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        doer(&mut tx, &self.spec, by)?;
        let rows = tx.query(
            &format!(
                "SELECT q.*,(SELECT e.email FROM alt_account_emails e WHERE e.account=q.id AND e.is_primary) AS primary_email FROM ({}) q WHERE q.id>$1 ORDER BY q.id LIMIT $2",
                super::SELECT_ACCOUNT
            ),
            &[&after, &integer(limit as u64 + 1)?],
        )?;
        let mut found: Vec<AdministeredAccount> = (rows.iter())
            .map(|row| AdministeredAccount {
                id: row.get("id"),
                actor_id: row.get("actor_id"),
                login_name: row.get("login_name"),
                display_name: row.get("display_name"),
                kind: row.get("kind"),
                state: row.get("state"),
                administrator: row.get("administrator"),
                primary_email: row.get("primary_email"),
                public_email: row.get("public_email"),
            })
            .collect();
        tx.commit()?;
        let more = found.len() > limit;
        found.truncate(limit);
        let next = (found.last().filter(|_| more)).map(|last| last.id.clone());
        Ok((found, next))
    }
    /// The addresses that wait to be verified, the ones that waited longest
    /// first, a hundred at most: an instance that sends no mail has an
    /// administrator verify them.
    pub fn unverified_emails(&mut self, by: Authority<'_>) -> Result<Vec<UnverifiedEmail>> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        doer(&mut tx, &self.spec, by)?;
        let rows = tx.query(
            "SELECT e.account,n.name,p.display_name,e.email,e.added_at FROM alt_account_emails e JOIN alt_names n ON n.account=e.account AND n.retired_at IS NULL JOIN alt_account_profiles p ON p.account=e.account WHERE e.verified_at IS NULL ORDER BY e.added_at,e.account,e.email LIMIT 100",
            &[],
        )?;
        let found = (rows.iter())
            .map(|row| {
                Ok(UnverifiedEmail {
                    account: row.get(0),
                    login_name: row.get(1),
                    display_name: row.get(2),
                    email: row.get(3),
                    added_at_unix_ms: unsigned(row.get(4))?.to_string(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(found)
    }
}
