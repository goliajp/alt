//! What a diff prints in place of the patch: the names of the files that
//! changed, each with how it changed, or how much changed in each.

use super::between::Summary;
use super::listed::{Listed, letter};
use super::worktree::Worktree;
use super::*;
use crate::diffstat::{self, Change, FileStat};

impl NativeRepo<'_> {
    /// Each file staged as renamed: where HEAD has it, where the index
    /// has it, and how alike the two are, in percent.
    pub(in crate::native) fn staged_renames(&self) -> Res<Vec<(BString, BString, u32)>> {
        let staged = self.staged_changes()?;
        let old: Vec<WorkEntry> = staged.iter().filter_map(|s| s.old.clone()).collect();
        let new: Vec<WorkEntry> = staged.iter().filter_map(|s| s.new.clone()).collect();
        let changes = alt_worktree::changes(&old, &new);
        let pairs = self.pairs(&changes, true)?;
        let renamed = pairs.iter().filter(|pair| pair.old_path != pair.new_path);
        Ok(renamed
            .map(|pair| {
                let similarity = pair.similarity.unwrap_or(100);
                (pair.old_path.clone(), pair.new_path.clone(), similarity)
            })
            .collect())
    }

    pub(super) fn summarize(
        &self,
        listed: &[Listed<'_>],
        disk: Option<&Worktree>,
        summary: Summary,
        style: &Style<'_>,
        out: &mut impl Write,
    ) -> Res<()> {
        if summary == Summary::Stat {
            let mut files = Vec::with_capacity(listed.len());
            for entry in listed {
                files.push(match entry {
                    Listed::Unmerged(conflict) => FileStat {
                        name: style.name("", &conflict.path),
                        change: Change::Unmerged,
                    },
                    Listed::Ours(pair, _) | Listed::Changed(pair) => {
                        self.file_stat(pair, disk, style)?
                    }
                });
            }
            return Ok(out.write_all(&diffstat::render(&files))?);
        }
        for entry in listed {
            let (path, letter, from) = match entry {
                Listed::Unmerged(conflict) => (&conflict.path, "U".to_owned(), None),
                Listed::Ours(pair, _) | Listed::Changed(pair) => {
                    let renamed = pair.old_path != pair.new_path;
                    (
                        pair.new_path,
                        letter(pair),
                        renamed.then_some(pair.old_path),
                    )
                }
            };
            if summary == Summary::NameStatus {
                write!(out, "{letter}\t")?;
                if let Some(from) = from {
                    out.write_all(&style.name("", from))?;
                    out.write_all(b"\t")?;
                }
            }
            out.write_all(&style.name("", path))?;
            out.write_all(b"\n")?;
        }
        Ok(())
    }

    /// How much one file changed: lines added and removed, or the size of
    /// a binary file before and after.
    pub(super) fn file_stat(
        &self,
        pair: &Pair<'_>,
        disk: Option<&Worktree>,
        style: &Style<'_>,
    ) -> Res<FileStat> {
        let name = match pair.old_path == pair.new_path {
            true => style.name("", pair.new_path),
            false => diffstat::renamed(pair.old_path, pair.new_path),
        };
        let same = |old: &WorkEntry, new: &WorkEntry| old.oid == new.oid && disk.is_none();
        if let (Some(old), Some(new)) = (pair.old, pair.new)
            && same(old, new)
        {
            let change = Change::Lines(0, 0);
            return Ok(FileStat { name, change });
        }
        let old = self.side_bytes(pair.old, None)?;
        let new = self.side_bytes(pair.new, disk)?;
        let regular = |w: &&WorkEntry| w.mode & 0o170000 == 0o100000;
        let paths = [
            pair.old.filter(regular).map(|_| pair.old_path.as_bytes()),
            pair.new.filter(regular).map(|_| pair.new_path.as_bytes()),
        ];
        if style.sections.binary(paths, &old, &new)? {
            let change = Change::Binary(old.len(), new.len());
            return Ok(FileStat { name, change });
        }
        let (mut added, mut removed) = (0, 0);
        for hunk in alt_diff::hunks(&old, &new, 0) {
            added += hunk.lines.iter().filter(|(tag, _)| *tag == b'+').count();
            removed += hunk.lines.iter().filter(|(tag, _)| *tag == b'-').count();
        }
        let change = Change::Lines(added, removed);
        Ok(FileStat { name, change })
    }

    /// What a merge from `old` to `new` tells of how much changed: git's
    /// `--stat` of the two trees with renames found, and its summary or
    /// its compact summary; from nothing where there is no `old`.
    pub(in crate::native) fn merged_stat(
        &self,
        (old, new): (Option<ObjectId>, ObjectId),
        compact: bool,
    ) -> Res<Vec<u8>> {
        let old = match old {
            Some(old) => self.commit_entries(old)?,
            None => Vec::new(),
        };
        let new = self.commit_entries(new)?;
        let changes = alt_worktree::changes(&old, &new);
        let pairs = self.pairs(&changes, true)?;
        let style = self.diff_style()?;
        let mut files = Vec::with_capacity(pairs.len());
        for pair in &pairs {
            let mut file = self.file_stat(pair, None, &style)?;
            let renamed = pair.old_path != pair.new_path;
            if let (true, Some(told)) = (compact, compact_said(pair.old, pair.new, renamed)) {
                file.name.extend_from_slice(format!(" ({told})").as_bytes());
            }
            files.push(file);
        }
        let mut said = diffstat::render(&files);
        if !compact {
            said.extend_from_slice(self.summary_said(&pairs, &style).as_bytes());
        }
        Ok(said)
    }
}

/// What git's compact summary says beside the name of a file that is
/// made, deleted or changed in mode; `None` for anything else.
fn compact_said(
    old: Option<&WorkEntry>,
    new: Option<&WorkEntry>,
    renamed: bool,
) -> Option<&'static str> {
    let link = |mode: u32| mode & 0o170000 == 0o120000;
    match (old, new) {
        (None, Some(new)) if !renamed && link(new.mode) => Some("new +l"),
        (None, Some(new)) if !renamed && new.mode & 0o777 == 0o755 => Some("new +x"),
        (None, Some(_)) if !renamed => Some("new"),
        (Some(_), None) if !renamed => Some("gone"),
        (Some(old), Some(new)) if link(old.mode) && !link(new.mode) => Some("mode -l"),
        (Some(old), Some(new)) if !link(old.mode) && link(new.mode) => Some("mode +l"),
        (Some(old), Some(new)) if old.mode & 0o777 == 0o644 && new.mode & 0o777 == 0o755 => {
            Some("mode +x")
        }
        (Some(old), Some(new)) if old.mode & 0o777 == 0o755 && new.mode & 0o777 == 0o644 => {
            Some("mode -x")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(mode: u32) -> WorkEntry {
        WorkEntry {
            path: "f".into(),
            oid: ObjectId::from_hex(b"e69de29bb2d1d6434b8b29ae775ad8c2e48c5391").unwrap(),
            mode,
        }
    }

    #[test]
    fn the_compact_summary_says_what_git_says() {
        let (file, exe, link) = (entry(0o100644), entry(0o100755), entry(0o120000));
        assert_eq!(compact_said(None, Some(&file), false), Some("new"));
        assert_eq!(compact_said(None, Some(&exe), false), Some("new +x"));
        assert_eq!(compact_said(None, Some(&link), false), Some("new +l"));
        assert_eq!(compact_said(Some(&file), None, false), Some("gone"));
        assert_eq!(
            compact_said(Some(&file), Some(&exe), false),
            Some("mode +x")
        );
        assert_eq!(compact_said(Some(&exe), Some(&file), true), Some("mode -x"));
        assert_eq!(
            compact_said(Some(&link), Some(&file), false),
            Some("mode -l")
        );
        assert_eq!(
            compact_said(Some(&file), Some(&link), false),
            Some("mode +l")
        );
        assert_eq!(compact_said(Some(&file), Some(&file), true), None);
    }
}
