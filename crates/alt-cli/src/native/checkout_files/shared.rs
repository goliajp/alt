//! Whose file a name reaches: on a file system that takes two names for
//! one, a path that is to be written may be the file of another tracked
//! path under another spelling. Nothing is written there: the two paths
//! are one file, and a tree that holds both cannot stand.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::apart::{Coming, Respelled};
use super::asked::Asked;
use super::spelled::steps;
use super::*;

/// Some tracked paths, kept so that those a name may be another spelling
/// of are found without the file system: only they are looked at.
#[derive(Default)]
pub(in crate::native) struct Whose {
    /// where case is not told apart, the paths of plain letters by those
    /// letters in lower case
    lowered: HashMap<Vec<u8>, Vec<BString>>,
    /// the paths with a letter beyond those: a file system may take such
    /// a name for another in ways only it knows
    wide: Vec<BString>,
    folds: bool,
    /// which file each path looked at is
    files: HashMap<BString, Option<(u64, u64)>>,
    listed: Listed,
}

/// Whether a file system may take the two paths for one: step by step
/// they are the same letters but for their case where `folds`, or both
/// have letters beyond the plain ones, or one has where `folds`.
fn may_be_one(a: &[u8], b: &[u8], folds: bool) -> bool {
    let step = |(a, b): (&[u8], &[u8])| match (a.is_ascii(), b.is_ascii()) {
        (true, true) => a == b || (folds && a.eq_ignore_ascii_case(b)),
        (false, false) => true,
        _ => folds,
    };
    steps(a).count() == steps(b).count() && steps(a).zip(steps(b)).all(step)
}

impl Whose {
    /// The paths kept that `path` may be another spelling of.
    fn near(&self, path: &BString) -> Vec<BString> {
        let near = |other: &&BString| *other != path && may_be_one(path, other, self.folds);
        let plain = self.lowered.get(&path.to_ascii_lowercase());
        let plain = match path.is_ascii() {
            true => plain.into_iter().flatten().filter(near).collect(),
            false => self.lowered.values().flatten().filter(near).collect(),
        };
        let wide = self.wide.iter().filter(near);
        [plain, wide.collect::<Vec<_>>()]
            .concat()
            .into_iter()
            .cloned()
            .collect()
    }
}

impl NativeRepo<'_> {
    /// The paths `tracked`, kept to be asked whose file a name reaches.
    pub(in crate::native) fn whose<'p>(
        &self,
        tracked: impl Iterator<Item = &'p BString>,
    ) -> Res<Whose> {
        let mut whose = Whose {
            folds: self.folds()?,
            ..Whose::default()
        };
        for path in tracked {
            match path.is_ascii() {
                false => whose.wide.push(path.clone()),
                true if whose.folds => {
                    let lowered = whose.lowered.entry(path.to_ascii_lowercase());
                    lowered.or_default().push(path.clone());
                }
                true => {}
            }
        }
        Ok(whose)
    }

    fn file_of(&self, path: &BString, whose: &mut Whose) -> Res<Option<(u64, u64)>> {
        if let Some(known) = whose.files.get(path) {
            return Ok(*known);
        }
        let file = self.file_there(path)?;
        whose.files.insert(path.clone(), file);
        Ok(file)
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
        let Some(there) = self.file_there(path)? else {
            return Ok(None);
        };
        for other in whose.near(path) {
            if self.file_of(&other, whose)? != Some(there) {
                continue;
            }
            if self.listed_otherwise(path, &mut whose.listed)?
                || self.listed_otherwise(&other, &mut whose.listed)?
            {
                return Ok(Some(other));
            }
        }
        Ok(None)
    }

    /// The first of `pairs`, each of two paths neither of which has a
    /// file, that the file system takes for one path: asked of it, with
    /// no file to tell by.
    fn asked_one<'p>(
        &self,
        pairs: &'p [(BString, BString)],
    ) -> Res<Option<&'p (BString, BString)>> {
        if pairs.is_empty() {
            return Ok(None);
        }
        let both = pairs.iter().flat_map(|(a, b)| steps(a).chain(steps(b)));
        let names: BTreeSet<&[u8]> = both.collect();
        let groups = Asked::at(&self.root)?.grouped(names.into_iter())?;
        let mut group: HashMap<&[u8], usize> = HashMap::new();
        for (index, names) in groups.iter().enumerate() {
            group.extend(names.iter().map(|name| (*name, index)));
        }
        let folded = |path: &BString| -> Vec<usize> { steps(path).map(|s| group[s]).collect() };
        Ok(pairs.iter().find(|(a, b)| folded(a) == folded(b)))
    }

    /// The checks of an edit of the tree worked out path by path, and
    /// those of a checkout. A path the edit brings into the index, or
    /// writes where the index `before` had none, is refused where it
    /// names the file of a path the index keeps: it names no file of its
    /// own here, what is written at it is written into the other's, and
    /// an index that has both is of a tree that cannot stand. So is a
    /// file written or removed at a path the index had, where an index
    /// that came with both has another path of that file.
    pub(in crate::native) fn edit_apart(&self, coming: &Coming, before: &Index) -> Res<Respelled> {
        let had: HashSet<&BString> = before.entries.iter().map(|e| &e.path).collect();
        let kept = coming
            .held
            .iter()
            .copied()
            .filter(|path| had.contains(path));
        let mut whose = self.whose(kept)?;
        let come = coming.come.iter().map(|(path, _)| *path);
        let new = coming.held.iter().copied().chain(come.clone());
        let new: BTreeSet<&BString> = new.filter(|path| !had.contains(path)).collect();
        let mut unseen = Vec::new();
        for path in new {
            if self.file_there(path)?.is_some() {
                if let Some(other) = self.sharing(path, &mut whose)? {
                    return Err(folded::refused_as_one_file(path, &other));
                }
                continue;
            }
            for other in whose.near(path) {
                if self.file_of(&other, &mut whose)?.is_none() {
                    unseen.push((path.clone(), other));
                }
            }
        }
        if let Some((path, other)) = self.asked_one(&unseen)? {
            return Err(folded::refused_as_one_file(path, other));
        }
        let touched = come.chain(coming.leave.iter().copied());
        for path in touched.filter(|path| had.contains(path)) {
            if let Some(other) = self.sharing(path, &mut whose)? {
                return Err(folded::refused_as_shared(path, &other));
            }
        }
        self.kept_apart(coming)
    }

    /// Refuses the checkout that writes or removes the file of one of
    /// the paths `changed`, all in the index, where a path among `stay`
    /// has that file too: an index that came with both from a tree made
    /// where the two names are two files.
    pub(in crate::native) fn ensure_none_shared<'p>(
        &self,
        changed: impl Iterator<Item = &'p BString>,
        stay: impl Iterator<Item = &'p BString>,
    ) -> Res<()> {
        let mut whose = self.whose(stay)?;
        for path in changed {
            if let Some(other) = self.sharing(path, &mut whose)? {
                return Err(folded::refused_as_shared(path, &other));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::may_be_one;

    #[test]
    fn two_paths_may_be_one_only_where_each_step_may() {
        assert!(may_be_one(b"Dir/a", b"dir/A", true));
        assert!(!may_be_one(b"Dir/a", b"dir/A", false));
        assert!(!may_be_one(b"dir/a", b"dir/b", true));
        assert!(!may_be_one(b"dir/a", b"a", true));
        // a name composed in one way and in the other
        let (composed, apart) = ("d/\u{e9}", "d/e\u{301}");
        assert!(may_be_one(composed.as_bytes(), apart.as_bytes(), false));
        assert!(!may_be_one(composed.as_bytes(), b"D/e", false));
        // a letter beyond the plain ones may fold to a plain one
        assert!(may_be_one("\u{212a}".as_bytes(), b"k", true));
        assert!(!may_be_one("\u{212a}".as_bytes(), b"k", false));
    }
}
