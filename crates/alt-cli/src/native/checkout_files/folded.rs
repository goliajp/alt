//! A file system that takes names differing in case for one: there a
//! path a checkout brings may reach the file of a tracked path it takes
//! away. That file is not in the way of the checkout, and it is not
//! removed: it is the file of the path that comes.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;

use super::*;

impl NativeRepo<'_> {
    /// Whether a directory above `path`, the root of the tree or one
    /// beneath it, takes two names for one: each is asked itself, and
    /// none is taken to be as the root is.
    pub(in crate::native) fn takes_one_above(&self, path: &[u8]) -> Res<bool> {
        asking::Asking::new(self).takes_above(path)
    }

    /// Asks the directories above each of `paths` whose name is near
    /// another's, among them or among `others`, how they take names:
    /// what a command that begins a checkout has asked by its checks,
    /// for one that only finishes it. Nothing is asked a second time.
    pub(in crate::native) fn ask_near<'p>(
        &self,
        paths: impl Iterator<Item = &'p [u8]> + Clone,
        others: impl Iterator<Item = &'p [u8]>,
    ) -> Res<()> {
        let mut asking = asking::Asking::new(self);
        if asking.known(|known| std::mem::replace(&mut known.near_asked, true)) {
            return Ok(());
        }
        let nearby = near::Nearby::of(paths.clone(), others);
        for path in paths.filter(|path| nearby.near(path)) {
            asking.takes_above(path)?;
        }
        Ok(())
    }

    /// Whether this command has reason to read how directories list
    /// their files: it has been told of a directory that takes two
    /// names for one, by the checks made before anything is written,
    /// which ask the directories above every path whose name is near
    /// another's; or the tree is reached at its root by another
    /// spelling, as git tells that case is ignored. A file its directory
    /// lists otherwise than the index spells it is then written again
    /// under the spelling of the index, as by git. What the listings
    /// say is each directory's own answer.
    pub(in crate::native) fn told_of_one(&self) -> bool {
        let mut looked = self.looked.borrow_mut();
        let known = &mut looked.get_or_insert_default().names;
        let root = || import_config::folds_case(&self.root.join(".alt"));
        known.any_one() || *known.root_one.get_or_insert_with(root)
    }

    /// Names each of `changes` that writes a file again at a path the
    /// index `restored` lacks by the path of `restored`, one `current`
    /// lacks, whose file it reaches under another spelling: written
    /// there, the file takes the spelling the index it comes back to has
    /// for it.
    pub(in crate::native) fn named_as_indexed(
        &self,
        mut changes: Vec<FileChange>,
        restored: &Index,
        current: &Index,
    ) -> Res<Vec<FileChange>> {
        let paths = |index: &Index| -> HashSet<Vec<u8>> {
            index.entries.iter().map(|e| e.path.to_vec()).collect()
        };
        let (back, now) = (paths(restored), paths(current));
        let changed: HashSet<Vec<u8>> = changes.iter().map(|c| c.path.clone()).collect();
        let names = restored.entries.iter().map(|e| &e.path);
        let names: Vec<&BString> = names
            .filter(|p| !now.contains(p.as_slice()) && !changed.contains(p.as_slice()))
            .collect();
        for change in &mut changes {
            let file = |state: &Option<FileState>| {
                state.as_ref().is_some_and(|state| state.mode != 0o160000)
            };
            if !file(&change.before) || !file(&change.after) || back.contains(&change.path) {
                continue;
            }
            let path = BString::from(change.path.clone());
            if let Some(named) = self.shares(&path, names.iter().copied())? {
                change.path = named.to_vec();
            }
        }
        self.named_as_folded(&mut changes, &back, &names)?;
        Ok(changes)
    }

    /// Which file is at `path`, to the file system; `None` where none is.
    pub(in crate::native) fn file_there(&self, path: &BString) -> Res<Option<(u64, u64)>> {
        let found = self.abs(path)?.symlink_metadata().ok();
        Ok(found.map(|m| (m.dev(), m.ino())))
    }

    /// Whether the file found at `path`, a path the index does not have,
    /// is the file of one of the tracked paths `gone` that the checkout
    /// takes away, reached by another spelling of its name.
    pub(in crate::native) fn respells<'p>(
        &self,
        path: &BString,
        gone: impl Iterator<Item = &'p BString>,
    ) -> Res<bool> {
        // as git: a name is another spelling of one the index has only
        // where the two differ in the case of letters of the alphabet
        let near: Vec<&BString> = gone
            .filter(|other| *other != path && other.eq_ignore_ascii_case(path))
            .collect();
        if near.is_empty() || !asking::Asking::new(self).folds_above(path)? {
            return Ok(false);
        }
        let there = self.file_there(path)?;
        for other in near {
            if there.is_some() && self.file_there(other)? == there {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Takes out of `changes` the removal of each file that one of the
    /// paths `come`, which the checkout leaves a file at, reaches by
    /// another spelling: removing it would remove the file that path has.
    /// Where nothing else is to change at that path, the file as it is
    /// is written there again, and so takes the spelling of the path.
    pub(in crate::native) fn keep_respelled<'p>(
        &self,
        changes: &mut Vec<FileChange>,
        come: impl Iterator<Item = &'p BString>,
    ) -> Res<()> {
        let removed = |c: &FileChange| c.after.is_none() && c.before.is_some();
        if !changes.iter().any(removed) || !self.told_of_one() {
            return Ok(());
        }
        let leaving: HashSet<&[u8]> = changes
            .iter()
            .filter(|c| removed(c))
            .map(|c| c.path.as_slice())
            .collect();
        let mut reached = std::collections::HashMap::new();
        for path in come.filter(|path| !leaving.contains(path.as_slice())) {
            reached.extend(self.file_there(path)?.map(|file| (file, path)));
        }
        let written: HashSet<Vec<u8>> = changes.iter().map(|c| c.path.clone()).collect();
        let mut kept = Vec::with_capacity(changes.len());
        for change in changes.drain(..) {
            let there = match removed(&change) {
                true => self.file_there(&BString::from(change.path.clone()))?,
                false => None,
            };
            match there.and_then(|file| reached.get(&file)) {
                Some(path) if !written.contains(path.as_slice()) => kept.push(FileChange {
                    path: path.to_vec(),
                    before: change.before.clone(),
                    after: change.before,
                }),
                Some(_) => {}
                None => kept.push(change),
            }
        }
        *changes = kept;
        Ok(())
    }

    /// The path among `tracked` whose file `path` reaches by another
    /// spelling of its name; `None` where the file at `path` is no
    /// tracked path's.
    pub(in crate::native) fn shares<'p>(
        &self,
        path: &BString,
        tracked: impl Iterator<Item = &'p BString>,
    ) -> Res<Option<BString>> {
        if self.file_there(path)?.is_none() {
            return Ok(None);
        }
        let mut whose = self.whose(tracked.filter(|other| *other != path))?;
        self.sharing(path, &mut whose)
    }

    /// Why the file at `path`, which the index does not have, stops a
    /// checkout that brings the path: it is another tracked path's file
    /// under another spelling, or it is not tracked.
    pub(in crate::native) fn why_in_the_way<'p>(
        &self,
        path: &BString,
        tracked: impl Iterator<Item = &'p BString>,
    ) -> Res<String> {
        Ok(match self.shares(path, tracked)? {
            Some(other) => one_file(path, &other),
            None => format!("untracked working tree file '{path}' would be overwritten"),
        })
    }

    /// Refuses the checkout that the files at `in_the_way` stop where one
    /// of them is the file of a path among `tracked`: it is not an
    /// untracked file to move away.
    pub(in crate::native) fn ensure_apart<'p>(
        &self,
        in_the_way: &[BString],
        tracked: impl Iterator<Item = &'p BString> + Clone,
    ) -> Res<()> {
        for path in in_the_way {
            if let Some(other) = self.shares(path, tracked.clone())? {
                return Err(refused_as_one_file(path, &other));
            }
        }
        Ok(())
    }

    /// The paths among `entries` that reach one file with another of
    /// them, each group in the order of its paths: of a group the tree
    /// holds one file, with what the path written last put there.
    pub(in crate::native) fn collided(&self, entries: &[WorkEntry]) -> Res<Vec<Vec<BString>>> {
        if !self.may_meet(entries.iter().map(|e| &e.path))? {
            return Ok(Vec::new());
        }
        let mut reached: std::collections::BTreeMap<(u64, u64), Vec<BString>> = Default::default();
        for entry in entries.iter().filter(|e| e.mode != 0o160000) {
            if let Some(file) = self.file_there(&entry.path)? {
                reached.entry(file).or_default().push(entry.path.clone());
            }
        }
        let mut groups: Vec<_> = reached.into_values().filter(|g| g.len() > 1).collect();
        groups.sort();
        Ok(groups)
    }
}

/// Why nothing is written at `path`, a name that reaches the file of the
/// tracked path `other`: by another case, or by the same letters
/// composed otherwise.
pub(in crate::native) fn one_file(path: &BString, other: &BString) -> String {
    format!(
        "'{path}' and '{other}' are one file here, where the file system takes the two names for one: nothing is written at the one over the file of the other"
    )
}

/// The refusal of a command that would write at `path` over the file of
/// the tracked path `other`.
pub(in crate::native) fn refused_as_one_file(
    path: &BString,
    other: &BString,
) -> Box<dyn std::error::Error> {
    said::refused(&format!("error: {}\n", one_file(path, other)), 1)
}

/// What is said of the file at `path`, left as it is by a command that
/// goes on without it: the index has `other` too, which is that file.
pub(in crate::native) fn left_as_one_file(path: &BString, other: &BString) -> String {
    format!(
        "warning: '{path}' and '{other}' are one file here, where the file system takes the two names for one, and the index has both: the file is left as it is\n"
    )
}

/// The refusal of a command that would write or remove the file at
/// `path` where the index has `other` too, which is that file: a tree
/// made where the two names are two files, brought here by an import or
/// a clone, which wrote the one over the other.
pub(in crate::native) fn refused_as_shared(
    path: &BString,
    other: &BString,
) -> Box<dyn std::error::Error> {
    let said = format!(
        "error: '{path}' and '{other}' are one file here, where the file system takes the two names for one, and the index has both: the file of the one is not written or removed, which is the file of the other
         hint: take one of the two out of the index with `alt rm --cached <path>` and commit, or work on this branch in a workspace on a file system that tells the two names apart (`alt workspace add`)
"
    );
    said::refused(&said, 1)
}
