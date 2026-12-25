//! What a repair says of each tree, and how it ends.

use std::path::Path;

use crate::native::Res;
use crate::prompt::quoted;

/// What `repair` says on stderr: each link it set right and each tree it
/// could not, and whether there was any of those.
#[derive(Default)]
pub(super) struct Said {
    text: String,
    failed: bool,
    /// whether anything was written
    wrote: bool,
}

impl Said {
    pub(super) fn repaired(&mut self, why: &str, path: &Path) {
        self.text += &format!("repair: {why}: {}\n", path.display());
        self.wrote = true;
    }

    /// `written`, with what failed taken to have been done in part.
    pub(super) fn after(&mut self, written: Res<bool>) -> Res<bool> {
        self.wrote |= written.is_err();
        written
    }

    pub(super) fn failed(&mut self, why: &str, path: &Path) {
        self.text += &format!("error: {why}: {}\n", path.display());
        self.failed = true;
    }

    /// What there is to do about the tree said last.
    pub(super) fn next(&mut self, next: &str) {
        self.text += &format!("hint: {next}\n");
    }

    /// What a `.alt` file named before it was written, `None` where there
    /// was none, so that it can be put back by hand.
    pub(super) fn marked(&mut self, tree: &Path, before: Option<&Path>, now: &Path, name: &str) {
        let named = |root: &Path| format!("'{}', workspace '{name}'", root.display());
        let before = before.map_or("was not there".to_owned(), |root| {
            format!("named {}", named(root))
        });
        self.text += &format!(
            "changed: {} {before}; it names {} now\n",
            tree.join(".alt").display(),
            named(now)
        );
    }

    /// The removal of the workspaces `names`, whose tree is something else
    /// now: a removal refuses it but where `theirs`, the tree of another
    /// repository by that one's own record.
    pub(super) fn let_go(&mut self, names: &[String], theirs: bool) {
        if names.is_empty() {
            return;
        }
        let each = names
            .iter()
            .map(|name| format!("alt workspace remove {}", quoted(name)));
        let how = match theirs {
            true => "to drop the workspace and leave this tree as it is, run",
            false => {
                "to drop the workspace, run its removal, which refuses this tree and leaves it as it is"
            }
        };
        self.next(&format!("{how}: {}", each.collect::<Vec<_>>().join(" or ")));
    }

    /// Writes it. A failure where a tree could not be set right, which is
    /// a partial one where another was.
    pub(super) fn end(self) -> Res<()> {
        crate::diagnostics::emit(self.text.as_bytes())?;
        if !self.failed {
            return Ok(());
        }
        let first = self
            .text
            .lines()
            .find_map(|line| line.strip_prefix("error: "));
        let kind = crate::machine::REFUSED_AS_SAID;
        let mut failure = crate::machine::Failure::refusal(kind, first.unwrap_or_default());
        if self.wrote {
            failure.outcome = "partial";
        }
        Err(failure.into())
    }
}

/// The command that repairs `tree`.
pub(super) fn repair_command(tree: &Path) -> String {
    format!("alt workspace repair {}", quoted(&tree.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::Failure;

    #[test]
    fn a_write_that_failed_may_have_been_done_in_part() {
        let ended = |written: Res<bool>| {
            let mut said = Said::default();
            let _ = said.after(written);
            said.failed("no room", Path::new("/tree"));
            let error = said.end().unwrap_err();
            let failure = error.downcast_ref::<Failure>().unwrap();
            (failure.outcome, failure.message.clone())
        };
        let message = "no room: /tree".to_owned();
        let failed = ended(Err("no room".into()));
        assert_eq!(failed, ("partial", message.clone()));
        assert_eq!(ended(Ok(false)), ("not_applied", message));
    }
}
