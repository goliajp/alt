//! `alt status --porcelain` and `-s`: one line for each path, two letters
//! and its name, from the root of the tree as git's first porcelain format
//! has it or from where the command runs as git's short format has it.

use std::collections::BTreeMap;

use super::*;

/// The letters of a path in conflict, by the stages the index has for it.
pub(super) fn conflict_letters(stages: u8) -> [u8; 2] {
    *match stages {
        1 => b"DD",
        2 => b"AU",
        3 => b"UD",
        4 => b"UA",
        5 => b"DU",
        6 => b"AA",
        _ => b"UU",
    }
}

pub(super) fn letter(kind: ChangeKind) -> u8 {
    match kind {
        ChangeKind::Added => b'A',
        ChangeKind::Modified => b'M',
        ChangeKind::Deleted => b'D',
        ChangeKind::TypeChanged => b'T',
    }
}

/// A name as the short formats print it: quoted where git quotes it,
/// and where it has a space in it.
fn name(out: &mut impl Write, path: &[u8], quotepath: bool) -> Res<()> {
    let mut shown = Vec::new();
    crate::quote::write_path(&mut shown, path, quotepath)?;
    match shown.first() != Some(&b'"') && path.contains(&b' ') {
        true => {
            out.write_all(b"\"")?;
            out.write_all(&shown)?;
            out.write_all(b"\"")?;
        }
        false => out.write_all(&shown)?,
    }
    Ok(())
}

impl NativeRepo<'_> {
    pub(super) fn status_porcelain(
        &self,
        out: &mut impl Write,
        prefix: &str,
        st: &alt_worktree::Status,
        conflicts: &BTreeMap<BString, u8>,
    ) -> Res<()> {
        let quotepath = self.settings()?.get_bool("core", None, "quotepath");
        let quotepath = quotepath.transpose()?.unwrap_or(true);
        // each path with its two letters, and where it was before a rename
        let mut lines: BTreeMap<&BString, ([u8; 2], Option<BString>)> = BTreeMap::new();
        for (path, kind) in &st.staged {
            lines.entry(path).or_insert((*b"  ", None)).0[0] = letter(*kind);
        }
        for (path, kind) in &st.unstaged {
            lines.entry(path).or_insert((*b"  ", None)).0[1] = letter(*kind);
        }
        for (path, stages) in conflicts {
            lines.insert(path, (conflict_letters(*stages), None));
        }
        let added = |kind: ChangeKind| st.staged.iter().any(|(_, staged)| *staged == kind);
        if added(ChangeKind::Added) && added(ChangeKind::Deleted) {
            for (old, new, _) in self.staged_renames()? {
                let (Some(_), Some((new, line))) = (lines.remove(&old), lines.get_key_value(&new))
                else {
                    continue;
                };
                let renamed = ([b'R', line.0[1]], Some(old));
                lines.insert(new, renamed);
            }
        }
        for (path, (letters, from)) in &lines {
            out.write_all(letters)?;
            out.write_all(b" ")?;
            if let Some(from) = from {
                name(out, &pathspec::shown_from(prefix, from), quotepath)?;
                out.write_all(b" -> ")?;
            }
            name(out, &pathspec::shown_from(prefix, path), quotepath)?;
            out.write_all(b"\n")?;
        }
        for path in &st.untracked {
            out.write_all(b"?? ")?;
            name(out, &pathspec::shown_from(prefix, path), quotepath)?;
            out.write_all(b"\n")?;
        }
        Ok(())
    }
}
