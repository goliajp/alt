//! What one command asks the file system of names: whether two names
//! of a directory are one name there. It is asked of the directory
//! itself, by what the two names reach in it, and where neither reaches
//! anything, in a directory of its kind. Nothing is taken from what
//! holds at the root of the tree for a directory on another volume, or
//! for one the volume has fold case otherwise than the root.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;

use super::asked::Asked;
use super::kind::Kind;
use super::names::{File, Told};
use super::near::may_be_one;
use super::*;

/// How a directory takes names: whether it `folds` case, and whether the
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
/// nothing is asked twice, by whichever of its checks.
#[derive(Default)]
pub(in crate::native) struct Known {
    /// how the directories of each kind take names
    kinds: HashMap<Kind, Takes>,
    /// the volumes that mark none of their directories to fold case
    markless: HashSet<u64>,
    /// whether the root of the tree is reached by another spelling
    pub(super) root_one: Option<bool>,
    /// the mark of each directory asked for it
    pub(super) marks: HashMap<PathBuf, Option<bool>>,
    /// the directories the command left empty and in place, each by
    /// its volume and its number there
    pub(super) kept: HashSet<(u64, u64)>,
    /// whether the directories above the paths whose names are near
    /// another's have been asked
    pub(super) near_asked: bool,
    /// the directory the workspace keeps what is its own in, or that
    /// of the store while the workspace is being made, and its kind
    own: Option<(PathBuf, Kind)>,
    /// the directory that is there at or above each path, and its kind
    grounds: HashMap<Vec<u8>, (PathBuf, Kind)>,
    files: HashMap<Vec<u8>, Option<File>>,
    listed: HashMap<Vec<u8>, HashSet<OsString>>,
}

impl Known {
    /// Whether a kind of directory is known that takes two names for
    /// one.
    pub(in crate::native) fn any_one(&self) -> bool {
        self.kinds.values().any(|takes| takes.any())
    }

    /// What still holds of it once the command has written: how each
    /// kind of directory takes names.
    pub(in crate::native) fn after_writing(self) -> Known {
        Known {
            kinds: self.kinds,
            markless: self.markless,
            near_asked: self.near_asked,
            root_one: self.root_one,
            own: self.own,
            kept: self.kept,
            ..Known::default()
        }
    }
}

/// The file system of a working tree, asked of names. What it tells is
/// kept with what else the command found before it wrote, and holds
/// until it writes.
pub(in crate::native) struct Asking<'r, 'a> {
    repo: &'r NativeRepo<'a>,
    /// whether a directory is asked of two names neither of which
    /// reaches anything; where not, such names are taken for two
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
        Asking {
            repo,
            asks_of_none: true,
        }
    }

    /// The asking that takes two names neither of which reaches
    /// anything for two, and asks no directory of them.
    pub(super) fn of_files(repo: &'r NativeRepo<'a>) -> Self {
        Asking {
            repo,
            asks_of_none: false,
        }
    }

    /// What the command knows so far, which every asking of it shares.
    pub(super) fn known<T>(&self, of: impl FnOnce(&mut Known) -> T) -> T {
        let mut looked = self.repo.looked.borrow_mut();
        of(&mut looked.get_or_insert_default().names)
    }

    /// The directory that is there at `dir` or above it, the root of
    /// the tree for an empty path, and its kind: what is made beneath
    /// it takes its names as that kind does.
    fn ground(&mut self, dir: &[u8]) -> Res<(PathBuf, Kind)> {
        if let Some(known) = self.known(|known| known.grounds.get(dir).cloned()) {
            return Ok(known);
        }
        let mut at = match dir.is_empty() {
            true => self.repo.root.clone(),
            false => self.repo.abs(&BString::from(dir))?,
        };
        let volume = loop {
            match at.symlink_metadata() {
                Ok(found) if found.is_dir() => break found.dev(),
                Err(e) if at == self.repo.root => return Err(e.into()),
                _ => drop(at.pop()),
            }
        };
        let kind = self.known(|known| Kind::of(&at, volume, &mut known.markless));
        let found = (at.clone(), kind);
        self.known(|known| known.grounds.insert(dir.to_vec(), found.clone()));
        Ok(found)
    }

    /// A directory to ask in how names are taken in `at`, which is of
    /// `kind`: in the directory of the workspace where that is of the
    /// same kind, and else in `at` itself.
    fn asked(&mut self, at: &Path, kind: Kind) -> Res<Asked> {
        let (own, own_kind) = match self.known(|known| known.own.clone()) {
            Some(known) => known,
            None => {
                // a workspace that is being made has none yet: the store's
                // own is asked in, and never the directory of the workspaces
                let own = self.repo.index_path.parent().filter(|own| own.is_dir());
                let own = own.unwrap_or(&self.repo.store.alt_dir).to_owned();
                let volume = own.symlink_metadata()?.dev();
                let kind = self.known(|known| Kind::of(&own, volume, &mut known.markless));
                let found = (own.clone(), kind);
                self.known(|known| known.own = Some(found.clone()));
                found
            }
        };
        match own_kind == kind {
            true => Asked::own(&own),
            false => Asked::among(&own, at),
        }
    }

    /// A directory to ask in which names are one name at the root of
    /// the tree.
    pub(super) fn place(&mut self) -> Res<Asked> {
        let (at, kind) = self.ground(b"")?;
        self.asked(&at, kind)
    }

    /// How names are taken in `dir`: asked once of each kind of
    /// directory, with a letter in both its cases and one in both its
    /// forms.
    pub(in crate::native) fn takes(&mut self, dir: &[u8]) -> Res<Takes> {
        let (at, kind) = self.ground(dir)?;
        if let Some(known) = self.known(|known| known.kinds.get(&kind).copied()) {
            return Ok(known);
        }
        crash_point!("kind asked");
        let names: [&[u8]; 4] = [b"a", b"A", "\u{e4}".as_bytes(), "a\u{308}".as_bytes()];
        let groups = self.asked(&at, kind)?.grouped(names.into_iter())?;
        let one = |a, b| groups.iter().any(|g| g.contains(&a) && g.contains(&b));
        let takes = Takes {
            folds: one(names[0], names[1]),
            forms: one(names[2], names[3]),
        };
        self.known(|known| known.kinds.insert(kind, takes));
        Ok(takes)
    }

    /// Whether a directory above `path`, the root or any beneath it,
    /// takes two names for one.
    pub(super) fn takes_above(&mut self, path: &[u8]) -> Res<bool> {
        let within = (0..path.len()).filter(|at| path[*at] == b'/');
        for end in [0].into_iter().chain(within) {
            if self.takes(&path[..end])?.any() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// [`takes_above`](Self::takes_above), of case alone.
    pub(super) fn folds_above(&mut self, path: &[u8]) -> Res<bool> {
        let within = (0..path.len()).filter(|at| path[*at] == b'/');
        for end in [0].into_iter().chain(within) {
            if self.takes(&path[..end])?.folds {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `names` in groups of those that are one name in the directory
    /// at `dir`, which need not be there: asked in a directory made for
    /// the question, of the kind of the one that is there at or above it.
    pub(in crate::native) fn grouped<'n>(
        &mut self,
        dir: &[u8],
        names: Vec<&'n [u8]>,
    ) -> Res<Vec<Vec<&'n [u8]>>> {
        let (at, kind) = self.ground(dir)?;
        self.asked(&at, kind)?.grouped(names.into_iter())
    }

    fn there(&mut self, path: Vec<u8>) -> Res<Option<File>> {
        if let Some(known) = self.known(|known| known.files.get(&path).copied()) {
            return Ok(known);
        }
        let file = self.repo.file_there(&BString::from(path.clone()))?;
        self.known(|known| known.files.insert(path, file));
        Ok(file)
    }

    /// Whether `dir`, which is there, lists `name` so spelled.
    fn lists(&mut self, dir: &[u8], name: &[u8]) -> Res<bool> {
        if !self.known(|known| known.listed.contains_key(dir)) {
            let (at, _) = self.ground(dir)?;
            let mut names = HashSet::new();
            for entry in std::fs::read_dir(at)? {
                names.insert(entry?.file_name());
            }
            self.known(|known| known.listed.insert(dir.to_vec(), names));
        }
        let name = std::ffi::OsStr::from_bytes(name);
        Ok(self.known(|known| known.listed[dir].contains(name)))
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
