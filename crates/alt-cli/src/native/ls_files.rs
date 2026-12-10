//! `alt ls-files`: the paths of the index and of the working tree, as git
//! lists them. It reads and writes nothing under the control directory.

use std::io::ErrorKind;

use alt_git_index::IndexEntry;
use alt_worktree::Untracked;

use super::*;
use crate::ls_files::LsFiles;

impl NativeRepo<'_> {
    pub fn ls_files(&self, args: &LsFiles, out: &mut impl Write) -> Res<()> {
        let given: Vec<&str> = match args.paths.is_empty() {
            true => vec!["."],
            false => args.paths.iter().map(String::as_str).collect(),
        };
        let specs = given
            .iter()
            .map(|given| pathspec::Spec::parse(&self.root, &self.prefix, given))
            .collect::<Res<Vec<_>>>()?;
        let named = pathspec::Named::of(&specs);
        let listed = Listed {
            named: &named,
            shown_from: if args.full_name { "" } else { &self.prefix },
            quotepath: self.quotes_paths()?,
            nul: args.nul,
            stage: args.stage || args.unmerged,
            tags: args.tags,
            matched: match args.error_unmatch && !args.paths.is_empty() {
                true => Some(std::cell::RefCell::new(vec![false; specs.len()])),
                false => None,
            },
            specs: &specs,
        };
        let (index, _) = self.read_index()?;
        let cached = !(args.deleted || args.modified || args.others || args.unmerged);
        if args.others {
            let untracked = match args.exclude_standard {
                true => Untracked::All,
                false => Untracked::Hidden,
            };
            let mut snapshot = self.worktree_snapshot()?;
            let mut others = self.scan_delta(&mut snapshot, untracked)?.untracked;
            others.sort();
            for path in others.iter().filter(|path| named.has(path)) {
                listed.name(path, "? ", out)?;
            }
        }
        // each entry of the index is shown once for each list that has it,
        // the lists one after another, as git shows them
        let listed_whole = cached || args.cached || args.stage || args.unmerged;
        let changed = match args.modified {
            true => self.changed_paths()?,
            false => Default::default(),
        };
        for entry in &index.entries {
            if listed_whole && (!args.unmerged || entry.stage() != 0) {
                let tag = match (entry.stage(), entry.skip_worktree()) {
                    (0, false) => "H ",
                    (0, true) => "S ",
                    _ => "M ",
                };
                listed.entry(entry, tag, out)?;
            }
            if !(args.deleted || args.modified) || entry.skip_worktree() {
                continue;
            }
            let gone = self.gone(&entry.path)?;
            if gone && args.deleted {
                listed.entry(entry, "R ", out)?;
            }
            if args.modified && (gone || changed.contains(&entry.path)) {
                listed.entry(entry, "C ", out)?;
            }
        }
        listed.unmatched()
    }

    /// `core.quotePath`, on where it is not set.
    fn quotes_paths(&self) -> Res<bool> {
        let settings = self.settings()?;
        Ok(settings
            .get_bool("core", None, "quotepath")
            .transpose()?
            .unwrap_or(true))
    }

    /// The paths of the index whose file holds other content, or has
    /// another mode, than the index gives it; a path in conflict where
    /// its file is in place.
    fn changed_paths(&self) -> Res<std::collections::BTreeSet<BString>> {
        let mut snapshot = self.worktree_snapshot()?;
        let delta = self.scan_delta(&mut snapshot, Untracked::No)?;
        let changed = delta.changed.into_iter().map(|entry| entry.path);
        Ok(changed.chain(delta.unmerged).collect())
    }

    /// Whether nothing stands at the path of an entry, or a directory
    /// above it is a file.
    fn gone(&self, path: &BString) -> Res<bool> {
        match std::fs::symlink_metadata(self.abs(path)?) {
            Ok(_) => Ok(false),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                Ok(true)
            }
            Err(e) => Err(e.into()),
        }
    }
}

/// How the paths are written.
struct Listed<'a> {
    named: &'a pathspec::Named<'a>,
    /// where the paths are shown from
    shown_from: &'a str,
    /// `core.quotePath`: whether a byte past ASCII is quoted
    quotepath: bool,
    /// each path is written as it is and ends with NUL
    nul: bool,
    /// whether an entry is shown with its mode, object and stage
    stage: bool,
    /// whether a path is shown after the letter of its list
    tags: bool,
    /// with `--error-unmatch`, which of `specs` named a path shown
    matched: Option<std::cell::RefCell<Vec<bool>>>,
    specs: &'a [pathspec::Spec],
}

impl Listed<'_> {
    fn entry(&self, entry: &IndexEntry, tag: &str, out: &mut impl Write) -> Res<()> {
        if !self.named.has(&entry.path) {
            return Ok(());
        }
        if self.stage {
            let tag = if self.tags { tag } else { "" };
            let (mode, oid, stage) = (entry.mode, entry.oid, entry.stage());
            write!(out, "{tag}{mode:06o} {oid} {stage}\t")?;
            return self.name(&entry.path, "", out);
        }
        self.name(&entry.path, tag, out)
    }

    /// Writes `path` after `tag` where tags are shown.
    fn name(&self, path: &[u8], tag: &str, out: &mut impl Write) -> Res<()> {
        if let Some(matched) = &self.matched {
            let mut matched = matched.borrow_mut();
            for (spec, hit) in self.specs.iter().zip(matched.iter_mut()) {
                *hit |= !spec.exclude && spec.matches(path);
            }
        }
        if self.tags {
            out.write_all(tag.as_bytes())?;
        }
        let shown = pathspec::shown_from(self.shown_from, path);
        match self.nul {
            true => {
                out.write_all(&shown)?;
                out.write_all(b"\0")?;
            }
            false => {
                crate::quote::write_path(out, &shown, self.quotepath)?;
                out.write_all(b"\n")?;
            }
        }
        Ok(())
    }

    /// git's failure for the paths given that named nothing shown, with
    /// `--error-unmatch`.
    fn unmatched(&self) -> Res<()> {
        let Some(matched) = &self.matched else {
            return Ok(());
        };
        let mut said = String::new();
        for (spec, hit) in self.specs.iter().zip(matched.borrow().iter()) {
            if !hit && !spec.exclude {
                let given = &spec.given;
                said +=
                    &format!("error: pathspec '{given}' did not match any file(s) known to git\n");
            }
        }
        match said.is_empty() {
            true => Ok(()),
            false => Err(said::refused(&(said + "Did you forget to 'git add'?\n"), 1)),
        }
    }
}
