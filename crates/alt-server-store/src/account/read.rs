//! Reading accounts. An address that is not the public one of its account is
//! given only where it is asked for by name, and only to an administrator or
//! the operator.
use super::{Authority, doer, find};
use crate::database::Transaction;
use crate::store::{instance, integer, unsigned};
use crate::{Error, Result, Store};

#[derive(Clone, Debug, alt_json::ToJson)]
pub struct Account {
    pub id: String,
    /// what the account is called in credentials, grants and request keys
    pub actor_id: String,
    pub login_name: String,
    pub display_name: String,
    pub kind: String,
    pub parent: Option<String>,
    pub state: String,
    pub administrator: bool,
    pub generation: u64,
    pub password_login: bool,
    pub public_email: Option<String>,
    pub created_at_unix_ms: String,
}
#[derive(Clone, Debug, alt_json::ToJson)]
pub struct AccountEmail {
    pub email: String,
    pub verified_at_unix_ms: Option<String>,
    pub primary: bool,
    pub public: bool,
    pub attributes_commits: bool,
}
#[derive(Clone, Debug, alt_json::ToJson)]
pub struct AccountDetail {
    pub account: Account,
    /// every address of the account, where they were asked for
    #[json(skip_serializing_if = "Option::is_none")]
    pub emails: Option<Vec<AccountEmail>>,
}

/// an account with the name it has now; `WHERE` and what follows are the caller's
pub(crate) const SELECT_ACCOUNT: &str = "SELECT a.id,a.actor_id,n.name AS login_name,p.display_name,a.kind,a.parent,a.state,a.administrator,a.generation,a.created_at,EXISTS(SELECT 1 FROM alt_account_passwords w WHERE w.account=a.id) AS password_login,(SELECT e.email FROM alt_account_emails e WHERE e.account=a.id AND e.is_public) AS public_email FROM alt_accounts a JOIN alt_names n ON n.account=a.id AND n.retired_at IS NULL JOIN alt_account_profiles p ON p.account=a.id";

pub(crate) fn account_of(row: &alt_pg::Row) -> Result<Account> {
    Ok(Account {
        id: row.get("id"),
        actor_id: row.get("actor_id"),
        login_name: row.get("login_name"),
        display_name: row.get("display_name"),
        kind: row.get("kind"),
        parent: row.get("parent"),
        state: row.get("state"),
        administrator: row.get("administrator"),
        generation: unsigned(row.get("generation"))?,
        password_login: row.get("password_login"),
        public_email: row.get("public_email"),
        created_at_unix_ms: unsigned(row.get("created_at"))?.to_string(),
    })
}

/// the account of `id` as it is now, inside the transaction that changed it
pub(crate) fn current(tx: &mut Transaction<'_>, id: &str) -> Result<Account> {
    account_of(&tx.query_one(&format!("{SELECT_ACCOUNT} WHERE a.id=$1"), &[&id])?)
}

/// every address of the account `id`, in the order they were added
pub(crate) fn emails_of(tx: &mut Transaction<'_>, id: &str) -> Result<Vec<AccountEmail>> {
    let rows = tx.query(
        "SELECT email,verified_at,is_primary,is_public,attributes_commits FROM alt_account_emails WHERE account=$1 ORDER BY added_at,email",
        &[&id],
    )?;
    let email = |row: &alt_pg::Row| {
        Ok(AccountEmail {
            email: row.get(0),
            verified_at_unix_ms: (row.get::<_, Option<i64>>(1))
                .map(|at| unsigned(at).map(|at| at.to_string()))
                .transpose()?,
            primary: row.get(2),
            public: row.get(3),
            attributes_commits: row.get(4),
        })
    };
    rows.iter().map(email).collect()
}

/// what a page of accounts may be asked for with
fn page(limit: usize, after: &str) -> Result<()> {
    if limit == 0 || limit > 100 || after.len() > 128 {
        return Err(Error::Limit("account page"));
    }
    Ok(())
}

impl Store {
    /// Accounts in the order of their ids, after the id `after`.
    pub fn accounts(
        &mut self,
        by: Authority<'_>,
        after: &str,
        limit: usize,
    ) -> Result<Vec<Account>> {
        page(limit, after)?;
        self.listed(by, after, limit)
    }
    /// A page of up to `limit` accounts after the id `after`, and the id to
    /// ask for the next page after, where another follows.
    pub fn account_page(
        &mut self,
        by: Authority<'_>,
        after: &str,
        limit: usize,
    ) -> Result<(Vec<Account>, Option<String>)> {
        page(limit, after)?;
        // one more than the page says whether another follows
        let mut found = self.listed(by, after, limit + 1)?;
        let more = found.len() > limit;
        found.truncate(limit);
        let next = (found.last().filter(|_| more)).map(|last| last.id.clone());
        Ok((found, next))
    }
    fn listed(&mut self, by: Authority<'_>, after: &str, count: usize) -> Result<Vec<Account>> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        doer(&mut tx, &self.spec, by)?;
        let rows = tx.query(
            &format!("{SELECT_ACCOUNT} WHERE a.id>$1 ORDER BY a.id LIMIT $2"),
            &[&after, &integer(count as u64)?],
        )?;
        let found = rows.iter().map(account_of).collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(found)
    }
    /// One account, by its id or its login name; with every address it has
    /// where `private_emails` asks for them.
    pub fn account(
        &mut self,
        by: Authority<'_>,
        reference: &str,
        private_emails: bool,
    ) -> Result<AccountDetail> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        doer(&mut tx, &self.spec, by)?;
        let id = find(&mut tx, reference)?;
        let account = current(&mut tx, &id)?;
        let emails = match private_emails {
            true => Some(emails_of(&mut tx, &id)?),
            false => None,
        };
        tx.commit()?;
        Ok(AccountDetail { account, emails })
    }
}
