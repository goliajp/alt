//! What a diff prints in place of the patch: the names of the files that
//! changed, each with how it changed, or how much changed in each.

use super::between::Summary;
use super::worktree::Worktree;
use super::*;
use crate::diffstat::{self, Change, FileStat};

impl NativeRepo<'_> {
    /// Each file staged as renamed: where HEAD has it and where the
    /// index has it.
    pub(in crate::native) fn staged_renames(&self) -> Res<Vec<(BString, BString)>> {
        let staged = self.staged_changes()?;
        let old: Vec<WorkEntry> = staged.iter().filter_map(|s| s.old.clone()).collect();
        let new: Vec<WorkEntry> = staged.iter().filter_map(|s| s.new.clone()).collect();
        let changes = alt_worktree::changes(&old, &new);
        let pairs = self.pairs(&changes, true)?;
        let renamed = pairs.iter().filter(|pair| pair.old_path != pair.new_path);
        Ok(renamed
            .map(|pair| (pair.old_path.clone(), pair.new_path.clone()))
            .collect())
    }

    pub(super) fn summarize(
        &self,
        pairs: &[Pair<'_>],
        disk: Option<&Worktree>,
        (summary, filter): (Summary, Option<&str>),
        style: &Style<'_>,
        out: &mut impl Write,
    ) -> Res<()> {
        if summary == Summary::Stat {
            let mut files = Vec::with_capacity(pairs.len());
            for pair in pairs {
                files.push(self.file_stat(pair, disk, style)?);
            }
            return Ok(out.write_all(&diffstat::render(&files))?);
        }
        // against the files, a path in conflict is unmerged, and where
        // our side has it and the file is there it is modified as well
        let mut unmerged = std::collections::BTreeMap::new();
        if disk.is_some() {
            for entry in self
                .index()?
                .entries
                .iter()
                .filter(|entry| entry.stage() != 0)
            {
                *unmerged.entry(entry.path.clone()).or_insert(false) |= entry.stage() == 2;
            }
        }
        let mut lines: Vec<(&BString, String, Option<&BString>)> = Vec::new();
        for (path, ours) in &unmerged {
            lines.push((path, "U".to_owned(), None));
            let file = path.to_path().map(|path| self.root.join(path));
            if *ours && file.is_ok_and(|file| file.symlink_metadata().is_ok()) {
                lines.push((path, "M".to_owned(), None));
            }
        }
        for pair in pairs
            .iter()
            .filter(|pair| !unmerged.contains_key(pair.new_path))
        {
            let renamed = pair.old_path != pair.new_path;
            let kind = |w: &WorkEntry| w.mode & 0o170000;
            let letter = match (pair.old, pair.new) {
                (None, _) => "A".to_owned(),
                (_, None) => "D".to_owned(),
                _ if renamed => format!("R{:03}", pair.similarity.unwrap_or(100)),
                (Some(old), Some(new)) if kind(old) != kind(new) => "T".to_owned(),
                _ => "M".to_owned(),
            };
            lines.push((pair.new_path, letter, renamed.then_some(pair.old_path)));
        }
        // stable: an unmerged path stays before its own modification
        lines.sort_by(|a, b| a.0.cmp(b.0));
        for (path, letter, from) in &lines {
            if !filter.is_none_or(|filter| kept(filter, &letter[..1])) {
                continue;
            }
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
    fn file_stat(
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

/// Whether `--diff-filter=<filter>` keeps a file with the status
/// `letter`: one of the capital letters it names where it names any,
/// and none of the small ones.
fn kept(filter: &str, letter: &str) -> bool {
    let small = letter.to_ascii_lowercase();
    let named = filter.chars().any(|c| c.is_ascii_uppercase());
    !filter.contains(&small) && (!named || filter.contains(letter))
}
