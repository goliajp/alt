//! How the directories above a path are spelled, on a file system that
//! takes names differing in case for one. As by git, a checkout takes
//! away all that leaves before it writes: a directory left empty is
//! gone, and is made again under the spelling of the first path written
//! into it, while one that keeps a file keeps its spelling.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;

use super::asking::Asking;
use super::names::Told;
use super::near::{alike, may_be_one};
use super::*;

/// The names directories list, each read when first asked about and
/// again where a name is missed: one may have come since. A name found
/// missing stays so.
#[derive(Default)]
pub(in crate::native) struct Listed {
    names: HashMap<PathBuf, HashSet<OsString>>,
    missed: HashSet<PathBuf>,
    /// names are taken as `core.precomposeUnicode` has them taken
    composed: bool,
}

impl Listed {
    fn lists(&mut self, dir: &Path, name: &OsStr) -> Res<bool> {
        if self.names.get(dir).is_some_and(|n| n.contains(name)) {
            return Ok(true);
        }
        let at = dir.join(name);
        if self.missed.contains(&at) {
            return Ok(false);
        }
        let mut names = HashSet::new();
        for entry in std::fs::read_dir(dir)? {
            let listed = entry?.file_name();
            let composed = alt_worktree::composed(listed.as_bytes()).filter(|_| self.composed);
            names.insert(composed.map_or(listed, OsString::from_vec));
        }
        let found = names.contains(name);
        self.names.insert(dir.to_owned(), names);
        if !found {
            self.missed.insert(at);
        }
        Ok(found)
    }
}

impl Listed {
    /// The name `dir` lists for the file `name` reaches in it; `name`
    /// where it is listed so, or reaches none.
    fn name_of(&mut self, dir: &Path, name: &OsStr) -> Res<OsString> {
        let file = |name: &OsStr| {
            let there = dir.join(name).symlink_metadata().ok();
            there.map(|m| (m.dev(), m.ino()))
        };
        let reached = file(name);
        if reached.is_none() || self.lists(dir, name)? {
            return Ok(name.to_owned());
        }
        let names = self.names.get(dir).into_iter().flatten();
        let listed = names.into_iter().find(|listed| file(listed) == reached);
        Ok(listed.map_or_else(|| name.to_owned(), OsString::clone))
    }
}

pub(super) fn steps(path: &[u8]) -> impl Iterator<Item = &[u8]> + Clone {
    path.split(|b| *b == b'/')
}

impl NativeRepo<'_> {
    /// Whether a step of `path` that is there, a directory above it or
    /// the file itself, is listed under another spelling of its name:
    /// told by the directories themselves, which are read only by a
    /// command told of a directory that takes two names for one.
    pub(in crate::native) fn spelled_otherwise(
        &self,
        path: &[u8],
        listed: &mut Listed,
    ) -> Res<bool> {
        Ok(self.told_of_one() && self.listed_otherwise(path, listed)?)
    }

    /// [`spelled_otherwise`](Self::spelled_otherwise), asked of the
    /// directories whatever is known of how the file system takes names.
    pub(in crate::native) fn listed_otherwise(
        &self,
        path: &[u8],
        listed: &mut Listed,
    ) -> Res<bool> {
        if self.steps_above(path)?.is_err() {
            return Ok(false);
        }
        listed.composed = self.composes()?;
        let mut at = self.root.clone();
        for step in steps(path) {
            let name = OsStr::from_bytes(step);
            if at.join(name).symlink_metadata().is_err() {
                return Ok(false);
            }
            if !listed.lists(&at, name)? {
                return Ok(true);
            }
            at.push(name);
        }
        Ok(false)
    }

    /// The path `path` reaches a file by, as the directories list each
    /// step of it: the spelling a scan of the working tree finds it by.
    pub(in crate::native) fn as_listed(&self, path: &[u8], listed: &mut Listed) -> Res<BString> {
        listed.composed = self.composes()?;
        let (mut at, mut spelled) = (self.root.clone(), Vec::new());
        for step in steps(path) {
            let name = listed.name_of(&at, OsStr::from_bytes(step))?;
            if !spelled.is_empty() {
                spelled.push(b'/');
            }
            spelled.extend_from_slice(name.as_bytes());
            at.push(name);
        }
        Ok(BString::from(spelled))
    }

    /// Whether a name a directory lists is taken composed, as the scan
    /// of the working tree takes it.
    fn composes(&self) -> Res<bool> {
        crate::git_settings::precompose(&self.settings()?)
    }

    /// The path `listed`, put together of names read from directories,
    /// as the index would have it.
    pub(super) fn as_tracked(&self, listed: &[u8]) -> Res<BString> {
        let composed = alt_worktree::composed(listed).filter(|_| self.composes().unwrap_or(false));
        Ok(BString::from(composed.as_deref().unwrap_or(listed)))
    }

    /// Takes away, before the first of `written` is written, each file
    /// among them that is reached under another spelling of its name or
    /// of a directory above it, with the directories that leaves empty.
    pub(super) fn clear_respelled<'c>(
        &self,
        written: impl Iterator<Item = &'c FileChange>,
    ) -> Res<()> {
        if !self.told_of_one() {
            return Ok(());
        }
        let mut listed = Listed::default();
        let plain = |c: &&FileChange| c.after.as_ref().is_some_and(|s| s.mode != 0o160000);
        for change in written.filter(plain) {
            if !self.spelled_otherwise(&change.path, &mut listed)? {
                continue;
            }
            let abs = self.abs(&BString::from(change.path.clone()))?;
            match abs.symlink_metadata() {
                Ok(found) if found.is_dir() => continue,
                Ok(_) => {
                    crate::native::tree_state::wrote_file(&self.root);
                    crate::durable::remove_file(&abs)?;
                    crash_point!("checkout-file:respelled");
                }
                // taken away by the checkout this one finishes
                Err(_) if change.before.is_some() => {}
                Err(_) => {
                    self.respell_kept(&change.path)?;
                    continue;
                }
            }
            let mut above = abs.parent();
            while let Some(dir) = above
                && dir.symlink_metadata().is_err()
            {
                above = dir.parent();
            }
            self.prune_empty_dirs(above);
            self.respell_kept(&change.path)?;
        }
        Ok(())
    }

    /// Has each directory above `path` that was left empty and not
    /// taken away, being marked otherwise than the one it is in, listed
    /// under the spelling `path` has for it: as one made anew would be.
    fn respell_kept(&self, path: &[u8]) -> Res<()> {
        for at in (0..path.len()).filter(|at| path[*at] == b'/') {
            let wanted = BString::from(path[..at].to_vec());
            let dir = self.abs(&wanted)?;
            let empty = std::fs::read_dir(&dir).is_ok_and(|mut held| held.next().is_none());
            if !empty || !self.marked_apart(&dir) {
                continue;
            }
            let listed = self.as_listed(&wanted, &mut Listed::default())?;
            if listed != wanted {
                // by way of a name of its own: a directory that folds
                // case keeps the spelling of a name moved onto itself
                let mut drawn = [0u8; 8];
                alt_os::random::fill(&mut drawn);
                let drawn: String = drawn.iter().map(|byte| format!("{byte:02x}")).collect();
                let aside = dir.with_file_name(format!(".alt-respelt-{drawn}"));
                std::fs::rename(self.abs(&listed)?, &aside)?;
                std::fs::rename(&aside, &dir)?;
            }
        }
        Ok(())
    }

    /// Whether two of the paths that `changes` leave a file at spell a
    /// directory they share in two ways: which of the two it takes is
    /// then a matter of the order in which they are written.
    pub(super) fn spelled_two_ways(&self, changes: &[&FileChange]) -> Res<bool> {
        // the directories of each directory, by the paths that come
        let mut within: HashMap<&[u8], HashSet<&[u8]>> = HashMap::new();
        for change in changes.iter().filter(|c| c.after.is_some()) {
            let path = change.path.as_slice();
            let mut begin = 0;
            for end in (0..path.len()).filter(|at| path[*at] == b'/') {
                let above = &path[..begin.max(1) - 1];
                within.entry(above).or_default().insert(&path[begin..end]);
                begin = end + 1;
            }
        }
        // each directory is asked itself of the names in it that are
        // alike, and none is asked of names that are not
        let mut asking = Asking::new(self);
        for (above, names) in within.iter().filter(|(_, names)| names.len() > 1) {
            let alike = alike(names.iter().copied());
            let count = alike.len();
            if count > 1 && asking.grouped(above, alike)?.len() < count {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Names each of `changes` that puts a file where none is now, at a
    /// path that `back` lacks, by the path among `names` that is the
    /// same to the file system; a removal of the same checkout that lies
    /// above or beneath such a path is spelled along with it, so that
    /// the checks of the checkout find the one among the paths of the
    /// other.
    pub(super) fn named_as_folded(
        &self,
        changes: &mut [FileChange],
        back: &HashSet<Vec<u8>>,
        names: &[&BString],
    ) -> Res<()> {
        let comes = |c: &FileChange| {
            c.after.as_ref().is_some_and(|s| s.mode != 0o160000) && !back.contains(&c.path)
        };
        if names.is_empty() || !changes.iter().any(comes) {
            return Ok(());
        }
        // step by step, each directory asked itself of the two names in it
        let mut asking = Asking::new(self);
        let mut same = |path: &[u8], name: &[u8]| -> Res<bool> {
            let mut dir = 0;
            for (ours, theirs) in steps(path).zip(steps(name)) {
                if ours != theirs && !asking.one(&name[..dir.max(1) - 1], ours, theirs)? {
                    return Ok(false);
                }
                dir += theirs.len() + 1;
            }
            Ok(true)
        };
        let mut renamed: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        for change in changes.iter_mut().filter(|c| comes(c)) {
            let near = names.iter().filter(|n| may_be_one(&change.path, n, true));
            for named in near {
                if same(&change.path, named)? {
                    renamed.push((change.path.clone(), named.to_vec()));
                    change.path = named.to_vec();
                    break;
                }
            }
        }
        let inside = |path: &[u8], dir: &[u8]| {
            path.len() > dir.len() && path.starts_with(dir) && path[dir.len()] == b'/'
        };
        for change in changes.iter_mut().filter(|c| c.after.is_none()) {
            for (old, new) in &renamed {
                if inside(old, &change.path) {
                    // as many steps of the new path as the removal has
                    let count = steps(&change.path).count();
                    let kept: Vec<&[u8]> = steps(new).take(count).collect();
                    change.path = kept.join(&b'/');
                    break;
                }
                if inside(&change.path, old) {
                    change.path = [new, &change.path[old.len()..]].concat();
                    break;
                }
            }
        }
        Ok(())
    }
}
