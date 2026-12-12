//! What HEAD's log takes from the ref transactions of a rebase: the base
//! it goes onto, and the moves of HEAD git does not log.

use std::collections::HashMap;

use alt_git_codec::ObjectId;

use super::derived::oid;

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

/// Whether HEAD's move is one git does not log: a rebase forgotten,
/// which leaves HEAD where it got to.
pub(super) fn unlogged(verb: &str) -> bool {
    verb == "rebase-quit"
}
