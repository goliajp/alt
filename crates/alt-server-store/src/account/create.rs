//! Making an account.
use super::{Account, AccountKind, Authority, doer, login_name, new_id, record, resolve};
use crate::browser::audit_details;
use crate::store::{instance, integer, now};
use crate::{Error, Jsonb, Result, Store};
use alt_browser_auth::password_hash;

pub struct NewAccount<'a> {
    pub kind: AccountKind,
    pub login_name: &'a str,
    pub display_name: &'a str,
    pub administrator: bool,
    /// the person an agent stands under, by id or login name
    pub parent: Option<&'a str>,
    /// without one the account does not sign in with a password
    pub password: Option<&'a str>,
    /// The operator gives the account a name nobody else is given: the name the
    /// instance itself goes by is for an account of the instance.
    pub reserved_name: bool,
    /// The operator makes the account of an actor that tokens and grants were
    /// already issued to, as the first token of an instance is: they are the
    /// account's from then on. Without it the account goes by its own id.
    pub principal: Option<&'a str>,
}

pub(crate) fn display_name(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.chars().count() > 256 || value.chars().any(char::is_control)
    {
        return Err(Error::Precondition("display name"));
    }
    Ok(())
}

/// what an account of `new.kind` may not be made with
fn of_its_kind(new: &NewAccount<'_>) -> Result<()> {
    match new.kind {
        AccountKind::Managed => Err(Error::Precondition(
            "a managed account belongs to an organization, and this instance has none",
        )),
        AccountKind::Agent if new.parent.is_none() => Err(Error::Precondition(
            "an agent account stands under a person: name its parent",
        )),
        AccountKind::Agent if new.administrator || new.password.is_some() => Err(
            Error::Precondition("an agent account is no administrator and has no password"),
        ),
        AccountKind::Human | AccountKind::Service if new.parent.is_some() => Err(
            Error::Precondition("only an agent account stands under another"),
        ),
        _ => Ok(()),
    }
}

/// what an account may be called on the protocol where it is not its own id
fn principal(actor: &str) -> Result<()> {
    alt_remote_protocol::Scope {
        installation_id: actor.into(),
        repository_instance_id: "actor".into(),
        recovery_epoch: 1,
    }
    .validate()?;
    if actor.starts_with("acct_") {
        return Err(Error::Precondition(
            "an actor that begins like an account id",
        ));
    }
    crate::store::not_the_operator(actor)
}

impl Store {
    /// The id of the account is made here and is what its tokens and grants are
    /// issued to. The password is hashed between two transactions: the first
    /// refuses whoever may not ask before the hashing is paid for.
    pub fn create_account(&mut self, by: Authority<'_>, new: &NewAccount<'_>) -> Result<Account> {
        let name = login_name(new.login_name)?;
        display_name(new.display_name)?;
        of_its_kind(new)?;
        new.principal.map(principal).transpose()?;
        {
            let mut tx = self.client.transaction()?;
            instance(&mut tx, &self.spec, &self.signing_key)?;
            doer(&mut tx, &self.spec, by)?;
            tx.commit()?;
        }
        let hash = (new.password)
            .map(|password| {
                password_hash(password).map_err(|_| Error::Precondition("password policy"))
            })
            .transpose()?;
        let mut tx = self.client.transaction()?;
        tx.query_one(
            "SELECT singleton FROM alt_instance WHERE singleton FOR UPDATE",
            &[],
        )?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let doer = doer(&mut tx, &self.spec, by)?;
        let reserved = "SELECT EXISTS(SELECT 1 FROM alt_reserved_names WHERE name=$1)";
        if !(new.reserved_name && doer.operator) && tx.query_one(reserved, &[&name])?.get(0) {
            return Err(Error::Precondition("login name is reserved"));
        }
        let parent = match new.parent {
            Some(reference) => {
                let parent = resolve(&mut tx, reference)?;
                let able = "SELECT kind IN ('human','managed') AND state='active' AND merged_into IS NULL AND closed_at IS NULL FROM alt_accounts WHERE id=$1";
                if !tx.query_one(able, &[&parent])?.get::<_, bool>(0) {
                    return Err(Error::Precondition(
                        "an agent account stands under an active account of a person",
                    ));
                }
                Some(parent)
            }
            None => None,
        };
        let id = new_id();
        let actor = match new.principal {
            Some(_) if !doer.operator => return Err(Error::Unauthorized),
            Some(actor) => actor,
            None => &id,
        };
        let time = integer(now(&mut tx)?)?;
        if tx.execute(
            "INSERT INTO alt_accounts(id,actor_id,kind,parent,administrator,created_at) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(actor_id) DO NOTHING",
            &[&id, &actor, &new.kind.as_str(), &parent, &new.administrator, &time],
        )? != 1
        {
            return Err(Error::Precondition("actor already has an account"));
        }
        // a name that was ever taken is not given again, to anyone
        if tx.execute(
            "INSERT INTO alt_names(name,account,claimed_at) VALUES($1,$2,$3) ON CONFLICT(name) DO NOTHING",
            &[&name, &id, &time],
        )? != 1
        {
            return Err(Error::Precondition("login name is taken"));
        }
        tx.execute(
            "INSERT INTO alt_account_profiles(account,display_name) VALUES($1,$2)",
            &[&id, &new.display_name],
        )?;
        if let Some(hash) = &hash {
            tx.execute(
                "INSERT INTO alt_account_passwords(account,hash,set_at) VALUES($1,$2,$3)",
                &[&id, hash, &time],
            )?;
        }
        // the name it took is in the table of names, with when: the facts hold ids alone
        let details = alt_json::json!({"kind":new.kind.as_str(),"administrator":new.administrator,"parent":parent,"password":hash.is_some(),"principal":new.principal.is_some()});
        record(&mut tx, &id, "account.created", &doer.fact, details.clone())?;
        audit_details(&mut tx, &doer.audit, "account.create", &id, &Jsonb(details))?;
        let account = super::read::current(&mut tx, &id)?;
        tx.commit().map_err(|_| Error::OutcomeUnknown)?;
        Ok(account)
    }
}
