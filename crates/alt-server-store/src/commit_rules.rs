//! The rules a repository may hold the commits of its refs to, by who signed
//! them. They are flags of its ref policies and off unless a policy sets them.
//! What a rule of a policy is asked about is every commit and tag the refs
//! under the policy come to reach by an update and did not reach before it,
//! whichever push brought the objects and whichever segment holds them: what
//! was pushed to a ref no rule holds is asked about when a ref under the rule
//! is moved to it.
use crate::account::email_address;
use crate::database::{BATCH_ROWS, Transaction};
use crate::{Error, Result};
use alt_git_codec::{Ident, ObjectId};
use alt_pack_segment::{Kind, Oid, SegmentSet};
use alt_remote_protocol::RefUpdate;
use alt_repository_service::RefPolicy;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

pub const COMMITTER: &str = "its committer address is not a verified address of the account that pushes (rule committer_is_pusher)";
pub const PRIVATE_AUTHOR: &str = "its author address is a private address of an account: commit with a public one (rule no_private_addresses)";
pub const PRIVATE_COMMITTER: &str = "its committer address is a private address of an account: commit with a public one (rule no_private_addresses)";
pub const PRIVATE_TAGGER: &str = "its tagger address is a private address of an account: tag with a public one (rule no_private_addresses)";

/// Who signed a commit or a tag a ref comes to reach: the addresses as accounts hold
/// them, and none where the object has an address no account could hold.
#[derive(Clone)]
struct Signed {
    oid: [u8; 20],
    tag: bool,
    author: Option<String>,
    /// of a tag, its tagger
    committer: Option<String>,
}

/// Who signed the object `data` of `kind`, where it is a commit or a tag: the
/// address of each line as Git reads the line, and none where Git reads none.
fn signed(kind: Kind, oid: [u8; 20], data: &[u8]) -> Option<Signed> {
    let held = |name: &[u8]| {
        let email = Ident::parse(Ident::line(data, name)?)?.email;
        email_address(std::str::from_utf8(email).ok()?).ok()
    };
    let (tag, author, committer) = match kind {
        Kind::Commit => (false, held(b"author"), held(b"committer")),
        Kind::Tag => (true, None, held(b"tagger")),
        _ => return None,
    };
    Some(Signed {
        oid,
        tag,
        author,
        committer,
    })
}

/// What the rules are asked about: the objects each is held to, in the order
/// the refs come to reach them.
#[derive(Default)]
struct Asked {
    committer_is_pusher: Vec<Signed>,
    no_private_addresses: Vec<Signed>,
}

/// What the updates `refs` make the refs under each policy with a rule reach
/// that the refs under the same policy, as they are `before`, do not: read
/// from `set`, which holds what the updates name, within `steps` commits.
/// What the refs reached before is not read, however much of it there is. A
/// ref that is deleted comes to reach nothing.
fn asked(
    policies: &[RefPolicy],
    before: &BTreeMap<String, ObjectId>,
    refs: &[RefUpdate],
    set: &SegmentSet,
    mut steps: usize,
) -> Result<Asked> {
    let key = |oid: &str| crate::pack_native::segment_key(oid);
    let mut asked = Asked::default();
    let mut read: BTreeMap<Oid, Option<Signed>> = BTreeMap::new();
    let mut listed = [BTreeSet::new(), BTreeSet::new()];
    for policy in policies {
        let ruled = [policy.committer_is_pusher, policy.no_private_addresses];
        let tips: Vec<Oid> = (refs.iter())
            .filter(|update| policy.refs.matches(&update.name))
            .filter_map(|update| key(update.new.as_deref()?))
            .collect();
        if ruled == [false, false] || tips.is_empty() {
            continue;
        }
        let bases: Vec<Oid> = (before.iter())
            .filter(|(name, _)| policy.refs.matches(name))
            .filter_map(|(_, oid)| Oid::try_from(oid.as_bytes()).ok())
            .collect();
        let anew = set
            .reached_anew(&tips, &bases, &mut steps)
            .map_err(unread)?;
        for oid in anew {
            let signed = match read.entry(oid) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(unknown) => {
                    let (kind, data) = set.read(&oid).map_err(unread)?;
                    unknown.insert(signed(kind, oid, &data))
                }
            };
            let Some(signed) = signed else {
                continue;
            };
            let lists = [
                &mut asked.committer_is_pusher,
                &mut asked.no_private_addresses,
            ];
            for ((list, ruled), listed) in lists.into_iter().zip(ruled).zip(&mut listed) {
                if ruled && listed.insert(oid) {
                    list.push(signed.clone());
                }
            }
        }
    }
    Ok(asked)
}

fn unread(error: alt_pack_segment::Error) -> Error {
    match error {
        alt_pack_segment::Error::Limit(what) => Error::Limit(what),
        _ => Error::Integrity(crate::packs::RECORD),
    }
}

/// Holds the updates `refs` that `actor` makes to the repository `current` to
/// the rules of its policies, inside the transaction that publishes them:
/// [`asked`] of `set` within `steps` commits, and [`held`].
pub(crate) fn held_to(
    tx: &mut Transaction<'_>,
    current: &alt_repository_service::RepositorySnapshot,
    (refs, actor, steps): (&[RefUpdate], &str, usize),
    set: &SegmentSet,
) -> Result<()> {
    let asked = asked(&current.policies, &current.refs, refs, set, steps)?;
    held(tx, actor, &asked)
}

/// Holds what is `asked` about to the rules, for the update `actor` makes,
/// inside the transaction that publishes it. A refusal names the first object
/// it is for and the rule, and no address: whose an address is, nobody is told.
fn held(tx: &mut Transaction<'_>, actor: &str, asked: &Asked) -> Result<()> {
    if !asked.committer_is_pusher.is_empty() {
        let own = tx.query(
            "SELECT e.email FROM alt_account_emails e JOIN alt_accounts a ON a.id=e.account WHERE a.actor_id=$1 AND e.verified_at IS NOT NULL",
            &[&actor],
        )?;
        let own: BTreeSet<String> = own.iter().map(|row| row.get(0)).collect();
        let by_another = |signed: &&Signed| {
            !signed.tag && !(signed.committer.as_ref()).is_some_and(|email| own.contains(email))
        };
        if let Some(signed) = asked.committer_is_pusher.iter().find(by_another) {
            return Err(Error::CommitRule(signed.oid, COMMITTER));
        }
    }
    if !asked.no_private_addresses.is_empty() {
        let signed_with: BTreeSet<&String> = (asked.no_private_addresses.iter())
            .flat_map(|signed| [&signed.author, &signed.committer])
            .flatten()
            .collect();
        let signed_with: Vec<&String> = signed_with.into_iter().collect();
        let mut private = BTreeSet::new();
        for batch in signed_with.chunks(BATCH_ROWS) {
            let rows = tx.query(
                "SELECT email FROM alt_account_emails WHERE verified_at IS NOT NULL AND NOT is_public AND email=ANY($1)",
                &[&batch],
            )?;
            private.extend(rows.iter().map(|row| row.get::<_, String>(0)));
        }
        let is =
            |email: &Option<String>| email.as_ref().is_some_and(|email| private.contains(email));
        for signed in &asked.no_private_addresses {
            let what = match (signed.tag, is(&signed.author), is(&signed.committer)) {
                (_, true, _) => PRIVATE_AUTHOR,
                (false, _, true) => PRIVATE_COMMITTER,
                (true, _, true) => PRIVATE_TAGGER,
                _ => continue,
            };
            return Err(Error::CommitRule(signed.oid, what));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_signed_an_object_is_who_git_reads_whatever_else_its_headers_have() {
        // a header that is no name and value, which Git passes over, and a
        // committer with two addresses, of which Git reads the first
        let commit = b"tree 1\nauthor A <A@Example.com> 1 +0000\n\
            committer B <first@example.com> <b@example.com> 1 +0000\nodd\n\nm\n";
        let read = signed(Kind::Commit, [0; 20], commit).unwrap();
        assert_eq!(
            (read.tag, read.author.as_deref(), read.committer.as_deref()),
            (false, Some("a@example.com"), Some("first@example.com"))
        );
        // an address no account could hold, and a line Git reads no address of
        let commit =
            b"tree 1\nauthor A < a@example.com > 1 +0000\ncommitter B b@example.com 1 +0000\n\nm\n";
        let read = signed(Kind::Commit, [0; 20], commit).unwrap();
        assert_eq!((read.author, read.committer), (None, None));
        let tag = b"object 1\ntype commit\ntag t\ntagger T <t@example.com> 1 +0000\n\nm\n";
        let read = signed(Kind::Tag, [0; 20], tag).unwrap();
        assert_eq!(
            (read.tag, read.author, read.committer.as_deref()),
            (true, None, Some("t@example.com"))
        );
        assert!(signed(Kind::Tree, [0; 20], b"").is_none());
    }
}
