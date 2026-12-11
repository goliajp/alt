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
}
