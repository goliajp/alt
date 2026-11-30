//! What one command asks the file system of names: whether two names
//! of a directory are one name there. It is asked of the directory
//! itself, by what the two names reach in it, and where neither reaches
//! anything, of the volume the directory is on. Nothing is taken from
//! what holds at the root of the tree for a directory on another volume.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;

use super::asked::Asked;
use super::names::{File, Told};
use super::near::may_be_one;
use super::*;

/// How a volume takes names: whether it `folds` case, and whether the
/// `forms` of a name, its letters put together or taken apart, are one.
#[derive(Clone, Copy)]
pub(in crate::native) struct Takes {
    pub(in crate::native) folds: bool,
    pub(in crate::native) forms: bool,
}

impl Takes {
    /// Whether any two names are one name.
    pub(in crate::native) fn any(self) -> bool {
        self.folds || self.forms
    }
}

/// What a command has been told by the file system of names so far:
/// nothing is asked twice.
#[derive(Default)]
pub(in crate::native) struct Known {
    volumes: HashMap<u64, Takes>,
    /// the directory that is there at or above each path, and its volume
    grounds: HashMap<Vec<u8>, (PathBuf, u64)>,
    files: HashMap<Vec<u8>, Option<File>>,
    listed: HashMap<Vec<u8>, HashSet<OsString>>,
}

/// The file system of a working tree, asked of names. What it tells is
/// kept with what else the command found before it wrote, and holds
/// until it writes.
pub(in crate::native) struct Asking<'r, 'a> {
    repo: &'r NativeRepo<'a>,
    known: Known,
    /// whether a volume is asked of two names neither of which reaches
    /// anything; where not, such names are taken for two
    asks_of_none: bool,
}

fn joined(dir: &[u8], name: &[u8]) -> Vec<u8> {
    match dir.is_empty() {
        true => name.to_vec(),
        false => [dir, b"/", name].concat(),
    }
}

impl<'r, 'a> Asking<'r, 'a> {
    pub(in crate::native) fn new(repo: &'r NativeRepo<'a>) -> Self {
        Self::of(repo, true)
    }

    /// The asking that takes two names neither of which reaches
    /// anything for two, and asks no volume of them.
    pub(super) fn of_files(repo: &'r NativeRepo<'a>) -> Self {
        Self::of(repo, false)
    }

    fn of(repo: &'r NativeRepo<'a>, asks_of_none: bool) -> Self {
        let mut looked = repo.looked.borrow_mut();
        let known = std::mem::take(&mut looked.get_or_insert_default().names);
        Asking {
            repo,
            known,
            asks_of_none,
        }
    }

    /// The directory that is there at `dir` or above it, the root of
    /// the tree for an empty path, and the volume it is on: what is
    /// made beneath it takes its names as that volume does.
    fn ground(&mut self, dir: &[u8]) -> Res<(PathBuf, u64)> {
        if let Some(known) = self.known.grounds.get(dir) {
            return Ok(known.clone());
        }
        let mut at = match dir.is_empty() {
            true => self.repo.root.clone(),
            false => self.repo.abs(&BString::from(dir))?,
        };
        let found = loop {
            match at.symlink_metadata() {
                Ok(found) if found.is_dir() => break (at, found.dev()),
                Err(e) if at == self.repo.root => return Err(e.into()),
                _ => drop(at.pop()),
            }
        };
        self.known.grounds.insert(dir.to_vec(), found.clone());
        Ok(found)
    }

    /// How names are taken in `dir`: asked once of each volume, with a
    /// letter in both its cases and one in both its forms.
    pub(in crate::native) fn takes(&mut self, dir: &[u8]) -> Res<Takes> {
        let (at, volume) = self.ground(dir)?;
        if let Some(known) = self.known.volumes.get(&volume) {
            return Ok(*known);
        }
        let names: [&[u8]; 4] = [b"a", b"A", "\u{e4}".as_bytes(), "a\u{308}".as_bytes()];
        let groups = Asked::on(&self.repo.root, &at)?.grouped(names.into_iter())?;
        let one = |a, b| groups.iter().any(|g| g.contains(&a) && g.contains(&b));
        let takes = Takes {
            folds: one(names[0], names[1]),
            forms: one(names[2], names[3]),
        };
        self.known.volumes.insert(volume, takes);
        Ok(takes)
    }

    /// `names` in groups of those that are one name in the directory
    /// at `dir`, which need not be there: asked of its volume, in a
    /// directory made for the question.
    pub(in crate::native) fn grouped<'n>(
        &mut self,
        dir: &[u8],
        names: Vec<&'n [u8]>,
    ) -> Res<Vec<Vec<&'n [u8]>>> {
        let (at, _) = self.ground(dir)?;
        Asked::on(&self.repo.root, &at)?.grouped(names.into_iter())
    }

    fn there(&mut self, path: Vec<u8>) -> Res<Option<File>> {
        if let Some(known) = self.known.files.get(&path) {
            return Ok(*known);
        }
        let file = self.repo.file_there(&BString::from(path.clone()))?;
        self.known.files.insert(path, file);
        Ok(file)
    }

    /// Whether `dir`, which is there, lists `name` so spelled.
    fn lists(&mut self, dir: &[u8], name: &[u8]) -> Res<bool> {
        if !self.known.listed.contains_key(dir) {
            let (at, _) = self.ground(dir)?;
            let mut names = HashSet::new();
            for entry in std::fs::read_dir(at)? {
                names.insert(entry?.file_name());
            }
            self.known.listed.insert(dir.to_vec(), names);
        }
        Ok(self.known.listed[dir].contains(std::ffi::OsStr::from_bytes(name)))
    }
}

impl Drop for Asking<'_, '_> {
    fn drop(&mut self) {
        let mut looked = self.repo.looked.borrow_mut();
        looked.get_or_insert_default().names = std::mem::take(&mut self.known);
    }
}

impl Told for Asking<'_, '_> {
    fn any(&mut self, dir: &[u8]) -> Res<bool> {
        Ok(self.takes(dir)?.any())
    }

    fn reaches(&mut self, dir: &[u8], name: &[u8]) -> Res<Option<File>> {
        self.there(joined(dir, name))
    }

    /// Whether the names `a` and `b` are one name in the directory at
    /// `dir`, which need not be there. Two names that reach one thing
    /// are one, unless the directory lists both: then they are two
    /// links to it. Where one reaches something and the other nothing
    /// they are two. Where neither reaches anything the volume is asked,
    /// in a directory made for the question.
    fn one(&mut self, dir: &[u8], a: &[u8], b: &[u8]) -> Res<bool> {
        let takes = self.takes(dir)?;
        if !takes.any() || !may_be_one(a, b, takes.folds) {
            return Ok(false);
        }
        crash_point!("name asked");
        let (first, second) = (self.there(joined(dir, a))?, self.there(joined(dir, b))?);
        match (first, second) {
            (Some(first), Some(second)) => {
                Ok(first == second && !(self.lists(dir, a)? && self.lists(dir, b)?))
            }
            (None, None) if self.asks_of_none => Ok(self.grouped(dir, vec![a, b])?.len() == 1),
            _ => Ok(false),
        }
    }
}
