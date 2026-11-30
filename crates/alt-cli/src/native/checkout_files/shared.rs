//! Whose file a name reaches: on a file system that takes two names for
//! one, a path that is to be written may be the file of another tracked
//! path under another spelling. Nothing is written there: the two paths
//! are one file, and a tree that holds both cannot stand.

use std::collections::{HashMap, HashSet};

use super::apart::{Coming, Respelled};
use super::*;

/// Which file each of some tracked paths is.
#[derive(Default)]
pub(in crate::native) struct Whose {
    files: HashMap<(u64, u64), BString>,
    listed: Listed,
}

impl NativeRepo<'_> {
    /// Which file each of `tracked` that is there is.
    pub(in crate::native) fn whose<'p>(
        &self,
        tracked: impl Iterator<Item = &'p BString>,
    ) -> Res<Whose> {
        let mut whose = Whose::default();
        for path in tracked {
            if let Some(file) = self.file_there(path)? {
                whose.files.insert(file, path.clone());
            }
        }
        Ok(whose)
    }

    /// The path among those of `whose` that has the file `path` reaches
    /// by another spelling of its name, or of a directory above it. Two
    /// names a directory lists are two links to a file, each a name of
    /// its own, and no spellings of one.
    pub(in crate::native) fn sharing(
        &self,
        path: &BString,
        whose: &mut Whose,
    ) -> Res<Option<BString>> {
        let there = self.file_there(path)?;
        let other = there.and_then(|file| whose.files.get(&file));
        let Some(other) = other.filter(|other| *other != path).cloned() else {
            return Ok(None);
        };
        let otherwise = self.listed_otherwise(path, &mut whose.listed)?
            || self.listed_otherwise(&other, &mut whose.listed)?;
        Ok(otherwise.then_some(other))
    }

    /// The checks of an edit of the tree worked out path by path: that it
    /// writes at no path the index `before` lacks where the file of a
    /// path it keeps is, and those of a checkout. Such a path names no
    /// file of its own here, and what is written at it is written into
    /// the other's.
    pub(in crate::native) fn edit_apart(&self, coming: &Coming, before: &Index) -> Res<Respelled> {
        let had: HashSet<&BString> = before.entries.iter().map(|e| &e.path).collect();
        let mut whose = None;
        for (path, _) in coming.come.iter().filter(|(path, _)| !had.contains(path)) {
            if self.file_there(path)?.is_none() {
                continue;
            }
            if whose.is_none() {
                let kept = coming.held.iter().copied();
                whose = Some(self.whose(kept.filter(|path| had.contains(path)))?);
            }
            let whose = whose.as_mut().expect("just made");
            if let Some(other) = self.sharing(path, whose)? {
                return Err(folded::refused_as_one_file(path, &other));
            }
        }
        self.kept_apart(coming)
    }
}
