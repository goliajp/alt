//! A file and a directory whose names differ in case alone, on a file
//! system that takes such names for one. A checkout that takes one away
//! and brings the other reaches the one that leaves by the spelling of
//! the one that comes, and removes it by that spelling. A tree that holds
//! both cannot stand there: it is refused before anything is written,
//! and an import checks out what a clone by git leaves of it.

use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;

use super::asking::Asking;
use super::near::lowered_ends;
use super::*;

/// A file, to the file system.
type File = (u64, u64);

/// The path that has each file.
type Files<'p> = HashMap<File, &'p BString>;

/// What a checkout is about to do, by its paths.
pub(in crate::native) struct Coming<'a> {
    /// the paths it leaves a file at, each with whether it is a submodule
    pub(in crate::native) come: Vec<(&'a BString, bool)>,
    /// the tracked paths it takes away
    pub(in crate::native) leave: Vec<&'a BString>,
    /// every path the tree holds once it is done
    pub(in crate::native) held: Vec<&'a BString>,
    /// the paths it brings: those it holds or leaves a file at that
    /// the index did not have
    pub(in crate::native) new: Vec<&'a BString>,
}

impl<'a> Coming<'a> {
    /// Whether a path that comes may be, or lie beneath or above,
    /// another spelling of a path that leaves or stays, told from the
    /// names alone: a name has a letter beyond the plain ones, or a
    /// path that comes and another are the same down to some step but
    /// for the case of their letters, and not the same.
    fn may_respell(&self) -> bool {
        let others = || self.leave.iter().chain(&self.held).copied();
        let come = || self.come.iter().map(|(path, _)| *path);
        if !come().chain(others()).all(|path| path.is_ascii()) {
            return true;
        }
        let mut spelled: HashMap<u64, &[u8]> = HashMap::new();
        for path in come() {
            for (hash, end) in lowered_ends(path) {
                spelled.entry(hash).or_insert(&path[..end]);
            }
        }
        let other = |path: &BString| {
            let found = |(hash, end)| spelled.get(&hash).is_some_and(|come| *come != &path[..end]);
            lowered_ends(path).any(found)
        };
        others().chain(come()).any(other)
    }

    /// The checkout that turns the tree of `old` into that of `target`,
    /// leaving the paths `same` as they are.
    pub(in crate::native) fn of(
        old: &'a [WorkEntry],
        target: &'a [WorkEntry],
        same: &HashSet<&[u8]>,
    ) -> Self {
        let stays: HashSet<&[u8]> = target.iter().map(|e| e.path.as_slice()).collect();
        let had: HashSet<&[u8]> = old.iter().map(|e| e.path.as_slice()).collect();
        let changed = target.iter().filter(|e| !same.contains(e.path.as_slice()));
        let new = target.iter().map(|e| &e.path);
        Coming {
            come: changed.map(|e| (&e.path, e.mode == 0o160000)).collect(),
            leave: old
                .iter()
                .map(|e| &e.path)
                .filter(|p| !stays.contains(p.as_slice()))
                .collect(),
            held: target.iter().map(|e| &e.path).collect(),
            new: new.filter(|p| !had.contains(p.as_slice())).collect(),
        }
    }
}

/// The files of paths that leave, by the spelling under which a path
/// that comes reaches each: the path found, and the tracked path it is.
pub(in crate::native) type Respelled = HashMap<Vec<u8>, BString>;

/// Has each removal among `changes` remove its file by the spelling a
/// path that comes reaches it under: the checks of the checkout, of its
/// undo and of its recovery then find it among the paths of the checkout.
pub(in crate::native) fn respell(changes: &mut [FileChange], respelled: &Respelled) {
    for (found, tracked) in respelled {
        let removal = changes
            .iter_mut()
            .find(|c| c.after.is_none() && c.path == tracked.as_slice());
        if let Some(change) = removal {
            change.path = found.clone();
        }
    }
}

/// Why a path is not checked out beside the path `other` that the tree
/// keeps: one is a file where the other needs a directory of that name.
pub(super) fn one_name(path: &BString, other: &BString) -> Box<dyn std::error::Error> {
    let why = format!(
        "'{path}' and '{other}' meet in one name here, where the file system takes the two spellings for one: a tree that holds both is not checked out"
    );
    crate::machine::Failure::refusal("precondition_failed", why).into()
}

impl NativeRepo<'_> {
    /// The file each of `paths` has, for those that have one.
    fn files_of<'p>(&self, paths: &[&'p BString]) -> Res<Files<'p>> {
        let mut files = HashMap::new();
        for path in paths {
            if let Some(file) = self.file_there(path)? {
                files.insert(file, *path);
            }
        }
        Ok(files)
    }

    /// The files in the directory at `path` that are none of `leave`,
    /// each with what it is to the file system.
    fn found_beneath(&self, path: &BString, leave: &HashSet<&[u8]>) -> Res<Vec<(BString, File)>> {
        let mut found = Vec::new();
        for inner in self.files_beneath(path)? {
            if !leave.contains(inner.as_slice())
                && let Some(file) = self.file_there(&inner)?
            {
                found.push((inner, file));
            }
        }
        Ok(found)
    }

    /// What every command that brings paths asks before it writes: that
    /// no path it brings is, here, the name of a path that stays; and
    /// where a path that comes meets the file of a path that leaves
    /// under another spelling of its name.
    pub(in crate::native) fn respelled_by(&self, coming: &Coming) -> Res<Respelled> {
        let mut asking = Asking::new(self);
        self.ensure_names_apart(coming, &mut asking)?;
        self.respelled_of(coming, &mut asking)
    }

    /// [`respelled_by`](Self::respelled_by) for the checkout that has
    /// asked already, and is now worked out.
    pub(in crate::native) fn respelled(&self, coming: &Coming) -> Res<Respelled> {
        self.respelled_of(coming, &mut Asking::new(self))
    }

    /// Where a path that comes meets the file of a path that leaves under
    /// another spelling of its name: a file where it needs a directory,
    /// or a directory where it is a file. Refused where the file met is
    /// that of a path the tree keeps. Where the root of the tree tells
    /// case apart, nothing is looked at unless the names themselves may
    /// be spellings of one another, and then a path is looked at only
    /// where a directory above it takes two names for one.
    pub(super) fn respelled_of(&self, coming: &Coming, asking: &mut Asking) -> Res<Respelled> {
        let (mut respelled, folds) = (Respelled::new(), self.folds()?);
        if !folds && !coming.may_respell() {
            return Ok(respelled);
        }
        let leave: HashSet<&[u8]> = coming.leave.iter().map(|p| p.as_slice()).collect();
        let mut known: Option<(Files, Files)> = None;
        let mut met = |found: BString, file: File, path: &BString| -> Res<()> {
            if known.is_none() {
                known = Some((self.files_of(&coming.leave)?, self.files_of(&coming.held)?));
            }
            let (leaving, held) = known.as_ref().expect("just read");
            match (leaving.get(&file), held.get(&file)) {
                (Some(left), _) => drop(respelled.insert(found.to_vec(), (*left).clone())),
                (None, Some(other)) if **other != found => return Err(one_name(path, other)),
                _ => {}
            }
            Ok(())
        };
        for (path, submodule) in &coming.come {
            let bytes = path.as_slice();
            if !folds && !asking.takes_above(bytes)? {
                continue;
            }
            let mut below_file = false;
            for at in (0..bytes.len()).filter(|at| bytes[*at] == b'/') {
                let parent = BString::from(bytes[..at].to_vec());
                match self.abs(&parent)?.symlink_metadata() {
                    Ok(found) if found.is_dir() => continue,
                    Ok(found) if !leave.contains(parent.as_slice()) => {
                        met(parent, (found.dev(), found.ino()), path)?;
                    }
                    _ => {}
                }
                below_file = true;
                break;
            }
            if below_file || *submodule {
                continue;
            }
            for (inner, file) in self.found_beneath(path, &leave)? {
                met(inner, file, path)?;
            }
        }
        Ok(respelled)
    }

    /// Both checks of a checkout that is worked out in one pass.
    pub(in crate::native) fn kept_apart(&self, coming: &Coming) -> Res<Respelled> {
        let respelled = self.respelled_by(coming)?;
        self.ensure_new_apart(coming)?;
        Ok(respelled)
    }

    /// The checks of a merge that stops: it writes its files beside the
    /// conflicts, and puts no file where a directory of its name leaves,
    /// nor a directory where such a file leaves.
    pub(in crate::native) fn ensure_none_respelled(&self, coming: &Coming) -> Res<()> {
        let respelled = self.kept_apart(coming)?;
        let Some((found, tracked)) = respelled.iter().next() else {
            return Ok(());
        };
        let found = BString::from(found.clone());
        let why = format!(
            "'{found}' is the file of '{tracked}' here, where the file system takes the two spellings for one: a merge that stops with conflicts does not put a file and a directory of one name in each other's place"
        );
        Err(crate::machine::Failure::refusal("precondition_failed", why).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coming<'a>(come: &'a [BString], leave: &'a [BString], held: &'a [BString]) -> Coming<'a> {
        Coming {
            come: come.iter().map(|path| (path, false)).collect(),
            leave: leave.iter().collect(),
            held: held.iter().collect(),
            new: Vec::new(),
        }
    }

    fn paths(of: &[&str]) -> Vec<BString> {
        of.iter().map(|path| BString::from(*path)).collect()
    }

    #[test]
    fn names_may_be_spellings_of_one_another_only_where_they_differ_in_case_down_to_a_step() {
        let held = paths(&["Makefile", "src/a.rs", "src/sub/b.rs", "doc/x"]);
        let none = paths(&[]);
        // what comes is spelled as what stays is, or is near none of it
        let come = paths(&["src/a.rs", "src/sub/c.rs", "new/file"]);
        assert!(!coming(&come, &none, &held).may_respell());
        // a file of another case, a directory of another case, and a
        // file where a directory of another case is
        for near in ["makefile", "SRC/new.rs", "src/SUB", "Doc"] {
            let come = paths(&[near]);
            assert!(coming(&come, &none, &held).may_respell(), "{near}");
            assert!(coming(&come, &held, &none).may_respell(), "{near}");
        }
        // two that come together
        assert!(coming(&paths(&["n/a", "N/b"]), &none, &none).may_respell());
        // and any letter beyond the plain ones, which the names do not tell of
        assert!(coming(&paths(&["caf\u{e9}"]), &none, &held).may_respell());
        assert!(coming(&paths(&["plain"]), &paths(&["\u{e9}"]), &none).may_respell());
    }
}
