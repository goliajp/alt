//! Whether an account may act, said in one place. Every check of it, in a
//! transaction or inside a statement, is made of what is here: what a merged or
//! a closed account may still do is decided by changing this file alone.
use crate::database::Transaction;
use crate::{Error, Result};

/// The state the row `a` of alt_accounts acts in: its own, or that of the
/// account it stands under where that one may do less. An agent is no more than
/// the person it acts for: disabled with that person, and reading only with
/// them. An account that was merged into another or closed does not act.
macro_rules! standing {
    () => {
        concat!(
            "CASE WHEN ",
            crate::account::gone!(),
            " OR EXISTS(SELECT 1 FROM alt_accounts p WHERE p.id=a.parent AND (p.state='disabled' OR p.merged_into IS NOT NULL OR p.closed_at IS NOT NULL)) THEN 'disabled' WHEN a.state='read_only' OR EXISTS(SELECT 1 FROM alt_accounts p WHERE p.id=a.parent AND p.state='read_only') THEN 'read_only' ELSE 'active' END"
        )
    };
}
/// Whether the row `a` of alt_accounts is of an account that acts no more by
/// what it is itself: disabled, merged into another, or closed. What is shown
/// of such an account to others is decided by this.
macro_rules! gone {
    () => {
        "(a.state='disabled' OR a.merged_into IS NOT NULL OR a.closed_at IS NOT NULL)"
    };
}
/// The standing of the account of the actor the SQL expression `$actor` gives,
/// and no value where that actor has no account: a token without an account is
/// held to nothing but itself.
macro_rules! standing_of {
    ($actor:literal) => {
        concat!(
            "(SELECT ",
            crate::account::standing!(),
            " FROM alt_accounts a WHERE a.actor_id=",
            $actor,
            ")"
        )
    };
}
pub(crate) use {gone, standing, standing_of};

/// The standing of the account of `actor`, where it has one. The row is held
/// shared until the transaction ends: a change of the state waits for it.
pub(crate) fn of_actor(tx: &mut Transaction<'_>, actor: &str) -> Result<Option<String>> {
    let found = tx.query_opt(
        concat!(
            "SELECT ",
            standing!(),
            " FROM alt_accounts a WHERE a.actor_id=$1 FOR SHARE OF a"
        ),
        &[&actor],
    )?;
    Ok(found.map(|row| row.get(0)))
}

/// whether the account of `actor` reads what it may read and changes nothing
pub(crate) fn reads_only(tx: &mut Transaction<'_>, actor: &str) -> Result<bool> {
    let found = tx.query_one(
        concat!(
            "SELECT COALESCE(",
            standing_of!("$1"),
            "='read_only',false)"
        ),
        &[&actor],
    )?;
    Ok(found.get(0))
}

/// An account that was merged into another or closed is changed by nobody.
pub(crate) fn open(tx: &mut Transaction<'_>, account: &str) -> Result<()> {
    let open = "SELECT merged_into IS NULL AND closed_at IS NULL FROM alt_accounts WHERE id=$1";
    if tx.query_one(open, &[&account])?.get(0) {
        Ok(())
    } else {
        Err(Error::Precondition("account is merged or closed"))
    }
}

/// An agent stands under the account of a person that can act, and under no
/// other; `agent` is the account that is to stand under `parent`, where it is
/// there already.
pub(crate) fn takes_agents(
    tx: &mut Transaction<'_>,
    parent: &str,
    agent: Option<&str>,
) -> Result<()> {
    let able = concat!(
        "SELECT a.id IS DISTINCT FROM $2 AND a.kind IN ('human','managed') AND ",
        standing!(),
        "='active' FROM alt_accounts a WHERE a.id=$1"
    );
    if tx.query_one(able, &[&parent, &agent])?.get(0) {
        Ok(())
    } else {
        Err(Error::Precondition(
            "an agent account stands under an active account of a person",
        ))
    }
}
