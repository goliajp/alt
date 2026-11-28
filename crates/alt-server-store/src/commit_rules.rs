//! The rules a repository may hold the commits of a push to, by who signed
//! them. They are flags of its ref policies and off unless a policy sets them:
//! a push is held to a rule where a ref it creates or moves is under a policy
//! that has it. What is looked at is every commit and tag the push brings.
use crate::account::email_address;
use crate::database::{BATCH_ROWS, Transaction};
use crate::{Error, Result};
use alt_git_codec::{Commit, Ident, Tag};
use alt_pack_segment::{Kind, Segment, SegmentSet};
use alt_remote_protocol::RefUpdate;
use alt_repository_service::RefPolicy;
use std::collections::BTreeSet;

pub const COMMITTER: &str = "its committer address is not a verified address of the account that pushes (rule committer_is_pusher)";
pub const PRIVATE_AUTHOR: &str = "its author address is a private address of an account: commit with a public one (rule no_private_addresses)";
pub const PRIVATE_COMMITTER: &str = "its committer address is a private address of an account: commit with a public one (rule no_private_addresses)";
pub const PRIVATE_TAGGER: &str = "its tagger address is a private address of an account: tag with a public one (rule no_private_addresses)";

#[derive(Clone, Copy, Default)]
pub(crate) struct Rules {
    committer_is_pusher: bool,
    no_private_addresses: bool,
}

impl Rules {
    /// the rules the updates `refs` are under
    pub(crate) fn of(policies: &[RefPolicy], refs: &[RefUpdate]) -> Self {
        let mut rules = Self::default();
        // a ref that is deleted brings no commit
        for update in refs.iter().filter(|update| update.new.is_some()) {
            for policy in policies.iter().filter(|p| p.refs.matches(&update.name)) {
                rules.committer_is_pusher |= policy.committer_is_pusher;
                rules.no_private_addresses |= policy.no_private_addresses;
            }
        }
        rules
    }
    pub(crate) fn any(self) -> bool {
        self.committer_is_pusher || self.no_private_addresses
    }
}

/// Who signed a commit or a tag a push brings: the addresses as accounts hold
/// them, and none where the object has an address no account could hold.
pub(crate) struct Signed {
    oid: [u8; 20],
    tag: bool,
    author: Option<String>,
    /// of a tag, its tagger
    committer: Option<String>,
}

/// who signed the object `data` of `kind`, where it is a commit or a tag that parses
pub(crate) fn signed(kind: Kind, oid: [u8; 20], data: &[u8]) -> Option<Signed> {
    let held = |line: Option<&[u8]>| {
        let email = Ident::parse(line?)?.email;
        email_address(std::str::from_utf8(email).ok()?).ok()
    };
    match kind {
        Kind::Commit => {
            let commit = Commit::parse(data).ok()?;
            Some(Signed {
                oid,
                tag: false,
                author: held(commit.author().map(|line| &line[..])),
                committer: held(commit.committer().map(|line| &line[..])),
            })
        }
        Kind::Tag => {
            let tag = Tag::parse(data).ok()?;
            Some(Signed {
                oid,
                tag: true,
                author: None,
                committer: held(tag.tagger().map(|line| &line[..])),
            })
        }
        _ => None,
    }
}

/// who signed each commit and tag of `segment`, which is one of `set`
pub(crate) fn brought(set: &SegmentSet, segment: &Segment) -> Result<Vec<Signed>> {
    let unread = |_| Error::Integrity(crate::packs::RECORD);
    let mut found = Vec::new();
    for index in 0..segment.len() {
        let record = segment.record(index).map_err(unread)?;
        if matches!(record.kind, Kind::Commit | Kind::Tag) {
            let (kind, data) = set.read(&record.oid).map_err(unread)?;
            found.extend(signed(kind, record.oid, &data));
        }
    }
    Ok(found)
}

/// Holds what the push of `actor` brings to `rules`, inside the transaction
/// that publishes it. A refusal names the first object it is for and the rule,
/// and no address: whose an address is, nobody is told.
pub(crate) fn held(
    tx: &mut Transaction<'_>,
    rules: Rules,
    actor: &str,
    brought: &[Signed],
) -> Result<()> {
    if rules.committer_is_pusher {
        let own = tx.query(
            "SELECT e.email FROM alt_account_emails e JOIN alt_accounts a ON a.id=e.account WHERE a.actor_id=$1 AND e.verified_at IS NOT NULL",
            &[&actor],
        )?;
        let own: BTreeSet<String> = own.iter().map(|row| row.get(0)).collect();
        let by_another = |signed: &&Signed| {
            !signed.tag && !(signed.committer.as_ref()).is_some_and(|email| own.contains(email))
        };
        if let Some(signed) = brought.iter().find(by_another) {
            return Err(Error::CommitRule(signed.oid, COMMITTER));
        }
    }
    if rules.no_private_addresses {
        let asked: BTreeSet<&String> = (brought.iter())
            .flat_map(|signed| [&signed.author, &signed.committer])
            .flatten()
            .collect();
        let asked: Vec<&String> = asked.into_iter().collect();
        let mut private = BTreeSet::new();
        for batch in asked.chunks(BATCH_ROWS) {
            let rows = tx.query(
                "SELECT email FROM alt_account_emails WHERE verified_at IS NOT NULL AND NOT is_public AND email=ANY($1)",
                &[&batch],
            )?;
            private.extend(rows.iter().map(|row| row.get::<_, String>(0)));
        }
        let is =
            |email: &Option<String>| email.as_ref().is_some_and(|email| private.contains(email));
        for signed in brought {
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
