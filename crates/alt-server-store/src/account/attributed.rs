//! Whose a commit is, by the address it was signed with and when: what the
//! facts of an address say it counted as at that time. The object is not
//! changed by it, and neither is what a clone gives.
use super::{EmailKeyFile, email_address};
use crate::database::Transaction;
use crate::store::{credential_row, instance};
use crate::{Credential, InstanceSpec, Result, Store};
use std::collections::{BTreeMap, BTreeSet};

/// the account an address counted as when something was signed with it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attributed {
    pub id: String,
    /// none where the account goes by no name any more
    pub login_name: Option<String>,
    pub display_name: String,
    /// the address the account shows to everyone, where it shows one and acts
    pub public_email: Option<String>,
    /// the account does not act: it is disabled, was merged into another or closed
    pub disabled: bool,
    /// Whoever asks is this account or administers the instance, and may be
    /// told what the object itself says.
    pub told_written: bool,
}

/// whose something signed with an address is, as whoever asks is told
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// the account the address counted as when it was signed
    Account(Attributed),
    /// No account's, by the facts of the address or because the account
    /// that holds it has it not count, and an address an account holds
    /// verified now and does not show. Whoever asks is neither that account
    /// nor administers the instance: they are told neither the address nor
    /// whose it is.
    Withheld,
    /// nobody's: the object says what there is to say
    Nobody,
}
impl Whose {
    pub fn account(self) -> Option<Attributed> {
        match self {
            Self::Account(account) => Some(account),
            Self::Withheld | Self::Nobody => None,
        }
    }
}

/// one fact of an address, as the periods are made of them
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fact {
    Began,
    Ended,
}

/// From when until when an address counted as which account, in the order of
/// the facts. An account is named by where it is in the list of the caller.
#[derive(Default)]
struct Periods(Vec<(usize, i64, Option<i64>)>);

impl Periods {
    fn fact(&mut self, account: usize, fact: Fact, at: i64) {
        match (fact, self.0.last_mut()) {
            // It counts as the same account again, and so does what was
            // signed while it did not: whether it counts is not told by when
            // a commit says it was signed.
            (Fact::Began, Some(period)) if period.0 == account => period.2 = None,
            (Fact::Began, last) => {
                // what counted as another account until now does so no longer
                if let Some(period) = last.filter(|period| period.2.is_none()) {
                    period.2 = Some(at);
                }
                self.0.push((account, at, None));
            }
            (Fact::Ended, Some(period)) if period.0 == account && period.2.is_none() => {
                period.2 = Some(at)
            }
            (Fact::Ended, _) => {}
        }
    }
    /// The account the address counted as at `at`. What was signed before
    /// anyone had the address is the first account's that had it: an address is
    /// verified after the commits it signed were made, and nobody had it then.
    /// What was signed after an account gave the address up, or stopped it
    /// from counting, is nobody's until an account has it again; once the
    /// same account has it count again, that is its own as well.
    fn at(&self, at: i64) -> Option<usize> {
        let first = self.0.first()?;
        if at < first.1 {
            return Some(first.0);
        }
        (self.0.iter())
            .find(|period| period.1 <= at && period.2.is_none_or(|end| at < end))
            .map(|period| period.0)
    }
}

/// the facts of the addresses, each with what its account is shown by
const FACTS: &str = concat!(
    "SELECT e.email_digest,e.event,e.occurred_at,",
    super::shown!(),
    " FROM alt_email_attribution_events e JOIN alt_accounts a ON a.id=e.account WHERE e.email_digest=ANY($1) AND e.event<>'released' ORDER BY e.sequence"
);
/// the addresses of `$1` an account holds verified and does not show, or has
/// not count for commits: each with that account and which of the two it is
const HELD: &str = "SELECT email,account,is_public,attributes_commits FROM alt_account_emails WHERE verified_at IS NOT NULL AND (NOT is_public OR NOT attributes_commits) AND email=ANY($1)";

/// who asks: the account of the credential, where it has one, and whether
/// it administers the instance
struct Asker {
    account: Option<String>,
    administers: bool,
}

impl Asker {
    fn of(tx: &mut Transaction<'_>, spec: &InstanceSpec, credential: &Credential) -> Result<Self> {
        let row = credential_row(tx, spec, credential)?;
        let actor: String = row.get(0);
        let account = tx.query_opt("SELECT id FROM alt_accounts WHERE actor_id=$1", &[&actor])?;
        Ok(Asker {
            account: account.map(|row| row.get(0)),
            // an account that only reads administers nothing
            administers: row.get::<_, bool>(5) && !crate::account::reads_only(tx, &actor)?,
        })
    }
    /// whether who asks is told what `account` keeps from everyone else
    fn told_of(&self, account: &str) -> bool {
        self.administers || self.account.as_deref() == Some(account)
    }
}

/// what the accounts that hold addresses now have set for them
#[derive(Default)]
struct Held {
    /// the addresses an account holds verified and does not show to who asks
    hidden: BTreeSet<String>,
    /// the addresses an account holds verified and has not count, each with that account
    off: BTreeMap<String, String>,
}

impl Held {
    fn of(tx: &mut Transaction<'_>, addresses: &[&String], asker: &Asker) -> Result<Self> {
        let mut held = Held::default();
        for row in tx.query(HELD, &[&addresses])? {
            let (email, account): (String, String) = (row.get(0), row.get(1));
            if !row.get::<_, bool>(2) && !asker.told_of(&account) {
                held.hidden.insert(email.clone());
            }
            if !row.get::<_, bool>(3) {
                held.off.insert(email, account);
            }
        }
        Ok(held)
    }
    /// what an address is that counts as no account
    fn unowned(&self, email: &Option<String>) -> Whose {
        match email {
            Some(email) if self.hidden.contains(email) => Whose::Withheld,
            _ => Whose::Nobody,
        }
    }
    /// What the address `email` is that its facts say counted as `account`:
    /// that account's, unless the account holds the address now and has it
    /// not count. Then no commit by the address is the account's, whenever
    /// it says it was signed.
    fn counted(&self, email: &Option<String>, account: &Attributed) -> Whose {
        let off = email.as_ref().and_then(|email| self.off.get(email));
        match off {
            Some(holder) if *holder == account.id => self.unowned(email),
            _ => Whose::Account(account.clone()),
        }
    }
}

/// The accounts the facts name that are under the digests of `of_digest`,
/// each digest with the address it is of, and from when until when each
/// address counted as which of them.
fn periods<'a>(
    tx: &mut Transaction<'_>,
    of_digest: &BTreeMap<String, &'a str>,
    asker: &Asker,
) -> Result<(Vec<Attributed>, BTreeMap<&'a str, Periods>)> {
    let digests: Vec<&String> = of_digest.keys().collect();
    let mut accounts: Vec<Attributed> = Vec::new();
    let mut periods: BTreeMap<&str, Periods> = BTreeMap::new();
    for row in tx.query(FACTS, &[&digests])? {
        let (digest, id): (String, String) = (row.get(0), row.get(3));
        let account = match accounts.iter().position(|account| account.id == id) {
            Some(found) => found,
            None => {
                let disabled: bool = row.get(7);
                accounts.push(Attributed {
                    told_written: asker.told_of(&id),
                    id,
                    login_name: row.get(4),
                    display_name: row.get(5),
                    public_email: row.get::<_, Option<String>>(6).filter(|_| !disabled),
                    disabled,
                });
                accounts.len() - 1
            }
        };
        let fact = match row.get::<_, &str>(1) {
            "began" => Fact::Began,
            _ => Fact::Ended,
        };
        let email = of_digest[&digest];
        (periods.entry(email).or_default()).fact(account, fact, row.get(2));
    }
    Ok((accounts, periods))
}

impl Store {
    /// The account each of `signed` counts as: an address as an object has it,
    /// and the seconds since the epoch it was signed at. All of a page are
    /// asked for with one statement. An address is compared as accounts hold
    /// them, its ASCII letters in lower case; one no account could hold, with
    /// a character outside ASCII in it, is nobody's. What was digested with a
    /// key that is lost is found by nothing, and is nobody's. While the
    /// account that holds an address has it not count for commits, nothing
    /// signed with it is that account's, whenever it says it was signed; what
    /// the facts say of the address holds again once it counts again, and
    /// once the account removes it. An address that is nobody's so, or by its
    /// facts, and that an account holds verified and does not show is
    /// withheld from everyone but that account and whoever administers the
    /// instance.
    pub fn attributed(
        &mut self,
        credential: &Credential,
        signed: &[(&str, i64)],
    ) -> Result<Vec<Whose>> {
        let mut tx = self.client.transaction()?;
        instance(&mut tx, &self.spec, &self.signing_key)?;
        let asker = Asker::of(&mut tx, &self.spec, credential)?;
        let held: Vec<Option<String>> = (signed.iter())
            .map(|(email, _)| email_address(email).ok())
            .collect();
        let addresses: Vec<&String> = held.iter().flatten().collect();
        let now = Held::of(&mut tx, &addresses, &asker)?;
        let unowned = |email: &Option<String>| now.unowned(email);
        let keys = match &self.email_keys {
            EmailKeyFile::Keys(keys) => keys,
            // Without its keys the instance finds no account of an address. It
            // says so where there is one to find: the page would show what an
            // account does not show.
            none => {
                let any = "SELECT EXISTS(SELECT 1 FROM alt_email_attribution_events)";
                if tx.query_one(any, &[])?.get(0) {
                    none.keys()?;
                }
                return Ok(held.iter().map(unowned).collect());
            }
        };
        // every way a fact may name an address of the page, and the address it is
        let mut of_digest = BTreeMap::new();
        for email in held.iter().flatten() {
            for digest in keys.digests(email).1 {
                of_digest.insert(digest, email.as_str());
            }
        }
        if of_digest.is_empty() {
            return Ok(held.iter().map(unowned).collect());
        }
        let (accounts, periods) = periods(&mut tx, &of_digest, &asker)?;
        tx.commit()?;
        let found = (held.iter().zip(signed)).map(|(email, (_, seconds))| {
            let at = seconds.saturating_mul(1000);
            let periods = email.as_deref().and_then(|email| periods.get(email));
            match periods.and_then(|periods| periods.at(at)) {
                Some(account) => now.counted(email, &accounts[account]),
                None => unowned(email),
            }
        });
        Ok(found.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_counts_as_the_account_that_had_it_then_and_before_anyone_had_it_as_the_first() {
        let mut periods = Periods::default();
        assert_eq!(periods.at(5), None);
        for (account, fact, at) in [
            (0, Fact::Began, 100),
            // said twice, as a key that was lost has it said again: no second period
            (0, Fact::Began, 100),
            (0, Fact::Ended, 200),
            // an end of what is not open, and one of an account that does not have it
            (0, Fact::Ended, 250),
            (1, Fact::Began, 300),
            (0, Fact::Ended, 350),
        ] {
            periods.fact(account, fact, at);
        }
        let at = |periods: &Periods, at| periods.at(at);
        let p = &periods;
        assert_eq!([at(p, i64::MIN), at(p, 0), at(p, 99)], [Some(0); 3]);
        assert_eq!([at(p, 100), at(p, 199)], [Some(0); 2]);
        assert_eq!([at(p, 200), at(p, 299)], [None; 2]);
        assert_eq!([at(p, 300), at(p, 350), at(p, i64::MAX)], [Some(1); 3]);
        // an account that has it count again after it stopped has it for the time between as well
        periods.fact(1, Fact::Ended, 400);
        assert_eq!([at(&periods, 399), at(&periods, 400)], [Some(1), None]);
        periods.fact(1, Fact::Began, 500);
        let p = &periods;
        assert_eq!(
            [at(p, 399), at(p, 400), at(p, 499), at(p, 500)],
            [Some(1); 4]
        );
        // a fact that begins one account's while another's is open ends the other's
        periods.fact(0, Fact::Began, 600);
        assert_eq!([periods.at(599), periods.at(600)], [Some(1), Some(0)]);
    }
}
