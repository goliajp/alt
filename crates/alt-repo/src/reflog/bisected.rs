//! What git logs of HEAD while a bisect of a native store has it on its
//! scratch ref: nothing as the bisect starts, for git checks nothing out
//! until there is a commit to test; a checkout of each commit tested;
//! and one back to where it started as it ends.

use alt_git_codec::ObjectId;

use super::{Move, Said};

/// The ref a head ref is on, where it is on one, and the commit it is at.
type At = (Option<String>, Option<ObjectId>);

/// A bisect under way, as far as the log of HEAD needs it.
#[derive(Default)]
pub(super) struct Bisecting {
    /// the branch HEAD was on when it started, none where it was detached
    from: Option<String>,
    /// a commit was checked out to test since it started
    checked: bool,
}

fn short(name: &str) -> String {
    name.strip_prefix("refs/heads/").unwrap_or(name).to_owned()
}

impl Bisecting {
    /// What git logs of HEAD for the bisect transaction `changes`, which
    /// took HEAD from `before` to `now`.
    pub(super) fn logged(
        &mut self,
        changes: &[alt_refs::RefChange],
        (before, now): (&At, &At),
        at_ms: u64,
    ) -> Option<Move> {
        let held = |at: &At| at.0.as_deref().is_some_and(|on| on.starts_with("bisect/"));
        // where git has HEAD before this: on the branch until a commit is
        // checked out, detached at the commit after
        let detached = self.checked || self.from.is_none();
        let from = match (&self.from, detached) {
            (Some(branch), false) => short(branch),
            _ => before.1?.to_string(),
        };
        let line = match (held(before), held(now)) {
            (false, true) => {
                *self = Bisecting {
                    from: before.0.clone(),
                    checked: false,
                };
                return None;
            }
            (true, true) => {
                let scratch = now.0.as_deref()?;
                if !changes.iter().any(|c| c.name == scratch) {
                    return None;
                }
                self.checked = true;
                // as by git's checkout, a detached HEAD that stays at its
                // commit is not logged
                if detached && before.1 == now.1 {
                    return None;
                }
                format!("checkout: moving from {from} to {}", now.1?)
            }
            (true, false) => {
                let new = now.1?;
                *self = Bisecting::default();
                if detached && now.0.is_none() && before.1 == Some(new) {
                    return None;
                }
                let to = now.0.as_deref().map_or(new.to_string(), short);
                format!("checkout: moving from {from} to {to}")
            }
            (false, false) => return None,
        };
        Some(Move {
            old: before.1,
            new: now.1,
            by: None,
            at_ms: Some(at_ms),
            said: Said::Kept(Some(line.into_bytes())),
        })
    }
}
