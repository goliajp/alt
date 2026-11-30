//! Changing what an account is: its kind, and whether it may act.
use super::{Account, AccountKind, AccountState, Authority, doer, record, resolve};
use crate::browser::audit_details;
use crate::database::Transaction;
use crate::store::instance;
use crate::{Error, Jsonb, Result, Store};

/// An instance that has an administrator that can act keeps one.
fn an_administrator_is_left(tx: &mut Transaction<'_>) -> Result<()> {
    let left = concat!(
        "SELECT EXISTS(SELECT 1 FROM alt_accounts a WHERE a.administrator AND ",
        super::standing!(),
        "='active')"
    );
    if tx.query_one(left, &[])?.get(0) {
        Ok(())
    } else {
        Err(Error::Precondition(
            "the last active administrator account stays one",
        ))
    }
}

impl Store {
    /// A person's account becomes a service's or the other way round, or either
    /// becomes an agent's under `parent`. An account is managed from the moment
    /// it is made or never. What the account was signed in with and every
    /// token issued to it end with the change: they say what kind it was.
    pub fn set_account_kind(
        &mut self,
        by: Authority<'_>,
        reference: &str,
        kind: AccountKind,
        parent: Option<&str>,
    ) -> Result<Account> {
        let mut tx = self.client.transaction()?;
        super::committed(&mut tx)?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let doer = doer(&mut tx, &self.spec, by)?;
        let id = resolve(&mut tx, reference)?;
        let row = tx.query_one(
            "SELECT kind,administrator,EXISTS(SELECT 1 FROM alt_account_passwords w WHERE w.account=a.id) FROM alt_accounts a WHERE id=$1",
            &[&id],
        )?;
        let before: String = row.get(0);
        let under: Option<String> =
            (tx.query_one("SELECT parent FROM alt_accounts WHERE id=$1", &[&id])?).get(0);
        if before == "managed" || kind == AccountKind::Managed {
            return Err(Error::Precondition(
                "an account is managed from when it is made, or never",
            ));
        }
        let parent = match (kind, parent) {
            (AccountKind::Agent, Some(reference)) => {
                if row.get::<_, bool>(1) || row.get::<_, bool>(2) {
                    return Err(Error::Precondition(
                        "an agent account is no administrator and has no password",
                    ));
                }
                let parent = resolve(&mut tx, reference)?;
                super::takes_agents(&mut tx, &parent, Some(&id))?;
                Some(parent)
            }
            (AccountKind::Agent, None) => {
                return Err(Error::Precondition(
                    "an agent account stands under a person: name its parent",
                ));
            }
            (_, Some(_)) => {
                return Err(Error::Precondition(
                    "only an agent account stands under another",
                ));
            }
            (_, None) => None,
        };
        let standing = "SELECT EXISTS(SELECT 1 FROM alt_accounts WHERE parent=$1)";
        if kind != AccountKind::Human && tx.query_one(standing, &[&id])?.get(0) {
            return Err(Error::Precondition(
                "agent accounts stand under this account",
            ));
        }
        // what it is already, it is not made again: no fact tells of no change
        if before == kind.as_str() && under == parent {
            return super::read::current(&mut tx, &id);
        }
        tx.execute(
            "UPDATE alt_accounts SET kind=$2,parent=$3,generation=generation+1 WHERE id=$1",
            &[&id, &kind.as_str(), &parent],
        )?;
        super::revoke_credentials(&mut tx, &id)?;
        let details = alt_json::json!({"from":before,"to":kind.as_str(),"parent":parent});
        record(
            &mut tx,
            &id,
            "account.kind_changed",
            &doer.fact,
            details.clone(),
        )?;
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::ACCOUNT_KIND,
            &id,
            &Jsonb(details),
        )?;
        let account = super::read::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
    /// Every session of the account ends with the change. An account that is
    /// disabled, or was, has every credential issued to it revoked as well.
    pub fn set_account_state(
        &mut self,
        by: Authority<'_>,
        reference: &str,
        state: AccountState,
    ) -> Result<Account> {
        let mut tx = self.client.transaction()?;
        super::committed(&mut tx)?;
        // Revocation updates both accounts and credentials. The instance barrier
        // is taken before either: requests hold its shared lock before theirs, so
        // no inverse order can deadlock an active request against revocation.
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let doer = doer(&mut tx, &self.spec, by)?;
        let id = resolve(&mut tx, reference)?;
        let before: String =
            (tx.query_one("SELECT state FROM alt_accounts WHERE id=$1", &[&id])?).get(0);
        if before == state.as_str() {
            return super::read::current(&mut tx, &id);
        }
        if state != AccountState::Active && doer.fact.is_account(&id) {
            return Err(Error::Precondition(
                "cannot disable the active administrator",
            ));
        }
        let had = concat!(
            "SELECT a.administrator AND ",
            super::standing!(),
            "='active' FROM alt_accounts a WHERE a.id=$1"
        );
        let had: bool = tx.query_one(had, &[&id])?.get(0);
        tx.execute(
            "UPDATE alt_accounts SET state=$2,generation=generation+1 WHERE id=$1",
            &[&id, &state.as_str()],
        )?;
        if had && state != AccountState::Active {
            an_administrator_is_left(&mut tx)?;
        }
        if state == AccountState::Disabled || before == "disabled" {
            super::revoke_credentials(&mut tx, &id)?;
        }
        let details = alt_json::json!({"from":before,"to":state.as_str()});
        record(
            &mut tx,
            &id,
            "account.state_changed",
            &doer.fact,
            details.clone(),
        )?;
        audit_details(
            &mut tx,
            &doer.audit,
            crate::audited::ACCOUNT_STATE,
            &id,
            &Jsonb(details),
        )?;
        let account = super::read::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
}
