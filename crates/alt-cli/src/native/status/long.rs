//! The long form of `alt status`, its sections as git has them.

use std::collections::BTreeMap;

use super::*;

/// How the long form of `status` names a path: from `prefix`, its bytes
/// as they are or quoted as git quotes them.
pub(super) struct Shown<'a> {
    pub(super) prefix: &'a str,
    pub(super) quote: bool,
    /// with git's hints under each heading, a blank line after each
    /// section and git's last line for a commit that has nothing to commit
    pub(super) hinted: bool,
}

impl Shown<'_> {
    /// git's hints under a heading, where they are shown.
    fn hint(&self, out: &mut impl Write, hints: &[&str]) -> Res<()> {
        for hint in hints.iter().filter(|_| self.hinted) {
            writeln!(out, "  ({hint})")?;
        }
        Ok(())
    }

    /// The blank line git ends a section with, where hints are shown.
    fn ended(&self, out: &mut impl Write) -> Res<()> {
        if self.hinted {
            writeln!(out)?;
        }
        Ok(())
    }

    fn name(&self, out: &mut impl Write, path: &BString) -> Res<()> {
        let shown = pathspec::shown_from(self.prefix, path);
        Ok(crate::quote::write_path(out, &shown, self.quote)?)
    }
}

/// One path of `status` after its `mark`.
fn path_line(out: &mut impl Write, mark: &str, shown: &Shown<'_>, path: &BString) -> Res<()> {
    write!(out, "\t{mark}")?;
    shown.name(out, path)?;
    Ok(out.write_all(b"\n")?)
}

fn mark(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "new file:   ",
        ChangeKind::Modified => "modified:   ",
        ChangeKind::Deleted => "deleted:    ",
        ChangeKind::TypeChanged => "typechange: ",
    }
}

/// The staged paths of the long form of `status`, a rename of `renamed`
/// on the line of its new path, from the old.
fn render_staged(
    out: &mut impl Write,
    shown: &Shown<'_>,
    staged: &[(BString, ChangeKind)],
    renamed: &BTreeMap<BString, BString>,
) -> Res<()> {
    let olds: std::collections::BTreeSet<&BString> = renamed.values().collect();
    writeln!(out, "Changes to be committed:")?;
    shown.hint(out, &["use \"git restore --staged <file>...\" to unstage"])?;
    for (path, kind) in staged.iter().filter(|(path, _)| !olds.contains(path)) {
        let Some(old) = renamed.get(path) else {
            path_line(out, mark(*kind), shown, path)?;
            continue;
        };
        out.write_all(b"\trenamed:    ")?;
        shown.name(out, old)?;
        out.write_all(b" -> ")?;
        shown.name(out, path)?;
        out.write_all(b"\n")?;
    }
    shown.ended(out)
}

/// The long form of `status`: its paths as `shown` names them, the
/// conflicted ones after the staged ones, as for git.
pub(super) fn render_status(
    out: &mut impl Write,
    shown: &Shown<'_>,
    st: &alt_worktree::Status,
    renamed: &BTreeMap<BString, BString>,
    conflicts: &BTreeMap<BString, u8>,
) -> Res<()> {
    if !st.staged.is_empty() {
        render_staged(out, shown, &st.staged, renamed)?;
    }
    if !conflicts.is_empty() {
        writeln!(out, "Unmerged paths:")?;
        for (p, stages) in conflicts {
            path_line(out, conflict_mark(*stages), shown, p)?;
        }
    }
    if !st.unstaged.is_empty() {
        writeln!(out, "Changes not staged for commit:")?;
        let deleted = st.unstaged.iter().any(|(_, k)| *k == ChangeKind::Deleted);
        let add = match deleted {
            true => "use \"git add/rm <file>...\" to update what will be committed",
            false => "use \"git add <file>...\" to update what will be committed",
        };
        let restore = "use \"git restore <file>...\" to discard changes in working directory";
        shown.hint(out, &[add, restore])?;
        for (p, k) in &st.unstaged {
            path_line(out, mark(*k), shown, p)?;
        }
        shown.ended(out)?;
    }
    if !st.untracked.is_empty() {
        writeln!(out, "Untracked files:")?;
        shown.hint(
            out,
            &["use \"git add <file>...\" to include in what will be committed"],
        )?;
        for p in &st.untracked {
            path_line(out, "", shown, p)?;
        }
        shown.ended(out)?;
    }
    let changed = st.staged.len() + st.unstaged.len() + st.untracked.len();
    let last = match () {
        _ if !shown.hinted => "nothing to commit, working tree clean",
        _ if !st.unstaged.is_empty() => {
            "no changes added to commit (use \"git add\" and/or \"git commit -a\")"
        }
        _ if !st.untracked.is_empty() => {
            "nothing added to commit but untracked files present (use \"git add\" to track)"
        }
        _ => "nothing to commit, working tree clean",
    };
    if shown.hinted || (conflicts.is_empty() && changed == 0) {
        writeln!(out, "{last}")?;
    }
    Ok(())
}

/// What git calls a conflicted path by the stages the index has for it:
/// 1 for the base, 2 for ours, 4 for theirs. Padded to one width, as the
/// marks of the other sections are to theirs.
fn conflict_mark(stages: u8) -> &'static str {
    match stages {
        1 => "both deleted:    ",
        2 => "added by us:     ",
        3 => "deleted by them: ",
        4 => "added by them:   ",
        5 => "deleted by us:   ",
        6 => "both added:      ",
        _ => "both modified:   ",
    }
}
