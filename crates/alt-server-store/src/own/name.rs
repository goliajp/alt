//! An account takes another login name. The name it had stays its own: it
//! leads to the account and is given to nobody else, and the account may take
//! it back.
use super::Asking;
use crate::account::{Account, committed, locked, name_of_one, record};
use crate::browser::{audit_details, binding};
use crate::store::{instance, integer, now};
use crate::{Credential, Error, Jsonb, Result, Store};
use alt_browser_auth::PublicOrigin;

impl Store {
    /// The login name of the account of the session is `name` from now on.
    /// A new name is held to what a name is held to when an account is made:
    /// its form, the names nobody is given, and that no other identity goes by
    /// the text. The row of the instance is taken for itself, as where an
    /// account is made: no token or grant is issued to the text meanwhile.
    pub fn set_own_login_name(
        &mut self,
        credential: &Credential,
        origin: &PublicOrigin,
        name: &str,
    ) -> Result<Account> {
        crate::account::login_name(name)?;
        let mut tx = self.client.transaction()?;
        committed(&mut tx)?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        binding(&mut tx, origin)?;
        let id = super::session_account(&mut tx, credential)?;
        locked(&mut tx, &[&id])?;
        let asking = Asking::ChangingConfirmed;
        let doer = super::doer(&mut tx, &self.spec, credential, &id, asking)?;
        let held = tx.query_opt(
            "SELECT account,retired_at IS NULL FROM alt_names WHERE name=$1 FOR UPDATE",
            &[&name],
        )?;
        let held = held.map(|row| (row.get::<_, Option<String>>(0), row.get::<_, bool>(1)));
        match &held {
            // the name it has is the name it keeps: nothing changes, and no fact says so
            Some((Some(holder), true)) if *holder == id => {
                return crate::account::current(&mut tx, &id);
            }
            Some((Some(holder), false)) if *holder == id => (),
            Some(_) => return Err(Error::Precondition("login name is taken")),
            None => {
                let reserved = "SELECT EXISTS(SELECT 1 FROM alt_reserved_names WHERE name=$1)";
                if tx.query_one(reserved, &[&name])?.get(0) {
                    return Err(Error::Precondition("login name is reserved"));
                }
            }
        }
        let actor: String =
            (tx.query_one("SELECT actor_id FROM alt_accounts WHERE id=$1", &[&id])?).get(0);
        name_of_one(&mut tx, name, &actor)?;
        let time = integer(now(&mut tx)?)?;
        tx.execute(
            "UPDATE alt_names SET retired_at=$2 WHERE account=$1 AND retired_at IS NULL",
            &[&id, &time],
        )?;
        match held {
            Some(_) => tx.execute(
                "UPDATE alt_names SET retired_at=NULL WHERE name=$1 AND account=$2",
                &[&name, &id],
            )?,
            None => tx.execute(
                "INSERT INTO alt_names(name,account,claimed_at) VALUES($1,$2,$3)",
                &[&name, &id, &time],
            )?,
        };
        // which name, the table of names says, with when: the facts hold ids alone
        let details = alt_json::json!({"taken_back":held.is_some()});
        record(&mut tx, &id, "name.changed", &doer.fact, details.clone())?;
        audit_details(
            &mut tx,
            &doer.audit,
            "account.login_name",
            &id,
            &Jsonb(details),
        )?;
        let account = crate::account::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
}
