//! What HEAD's log takes from the ref transactions of a rebase: the base
//! it goes onto, and the moves of HEAD git does not log.

use std::collections::HashMap;

use alt_git_codec::ObjectId;

use super::derived::{At, oid};

/// The new base of the rebase `changes` end, where they end one: it
/// ends where its scratch ref goes. One they begin is kept in `bases`.
pub(super) fn rebase_onto(
    bases: &mut HashMap<String, ObjectId>,
    verb: &str,
    changes: &[alt_refs::RefChange],
) -> Option<ObjectId> {
    let ended = changes.iter().filter(|c| c.new.is_none());
    let onto = ended.fold(None, |onto, c| onto.or(bases.remove(&c.name)));
    let begun = changes.iter().filter(|c| !c.name.starts_with("refs/"));
    for c in begun.filter(|_| verb == "rebase") {
        if let (None, Some(base)) = (&c.old, oid(&c.new)) {
            bases.insert(c.name.clone(), base);
        }
    }
    onto
}

/// Whether HEAD's move from `before` to `now` is one git does not log:
/// a rebase forgotten, and the end of one of a detached HEAD, which
/// leaves HEAD at the commit it was on.
pub(super) fn unlogged(verb: &str, before: &At, now: &At) -> bool {
    let held = before
        .0
        .as_deref()
        .is_some_and(|on| on.starts_with("rebase/"));
    verb == "rebase-quit" || (verb == "rebase" && held && now.0.is_none())
}
