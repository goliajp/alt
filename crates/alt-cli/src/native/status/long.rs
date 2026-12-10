//! The long form of `alt status`, its sections as git has them.

use std::collections::BTreeMap;

use super::*;

/// How the long form of `status` names a path: from `prefix`, its bytes
/// as they are or quoted as git quotes them.
pub(super) struct Shown<'a> {
    pub(super) prefix: &'a str,
    pub(super) quote: bool,
}

impl Shown<'_> {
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
    Ok(())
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
        for (p, k) in &st.unstaged {
            path_line(out, mark(*k), shown, p)?;
        }
    }
    if !st.untracked.is_empty() {
        writeln!(out, "Untracked files:")?;
        for p in &st.untracked {
            path_line(out, "", shown, p)?;
        }
    }
    let changed = st.staged.len() + st.unstaged.len() + st.untracked.len();
    if conflicts.is_empty() && changed == 0 {
        writeln!(out, "nothing to commit, working tree clean")?;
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
