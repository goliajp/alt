//! Whose file a name reaches: on a file system that takes two names for
//! one, a path that is to be written may be the file of another tracked
//! path under another spelling. Nothing is written there: the two paths
//! are one file, and a tree that holds both cannot stand.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::apart::{Coming, Respelled};
use super::asked::Asked;
use super::near::{lowered, may_be_one};
use super::spelled::steps;
use super::*;

/// Some tracked paths, kept so that those a name may be another spelling
/// of are found without the file system: only they are looked at.
#[derive(Default)]
pub(in crate::native) struct Whose {
    /// where case is not told apart, the paths of plain letters by those
    /// letters in lower case
    lowered: HashMap<Vec<u8>, Vec<BString>>,
    /// the paths gone through one by one: those with a letter beyond
    /// the plain ones, and every path where case is told apart
    rest: Vec<BString>,
    folds: bool,
    /// which file each path looked at is
    files: HashMap<BString, Option<(u64, u64)>>,
    listed: Listed,
}

impl Whose {
    /// The paths kept that `path` may be another spelling of.
    fn near(&self, path: &BString) -> Vec<BString> {
        if self.lowered.is_empty() && self.rest.is_empty() {
            return Vec::new();
        }
        let near = |other: &&BString| *other != path && may_be_one(path, other, self.folds);
        let plain = self.lowered.get(&path.to_ascii_lowercase());
        let plain = match path.is_ascii() {
            true => plain.into_iter().flatten().filter(near).collect(),
            false => self.lowered.values().flatten().filter(near).collect(),
        };
        let rest = self.rest.iter().filter(near);
        [plain, rest.collect::<Vec<_>>()]
            .concat()
            .into_iter()
            .cloned()
            .collect()
    }
}

impl NativeRepo<'_> {
    /// Whether the file system takes a name whose letters are put
    /// together and the same name with them taken apart for one name:
    /// asked of it, once for a checkout, with a letter that has been of
    /// two forms as long as there have been forms.
    pub(in crate::native) fn forms_one(&self) -> Res<bool> {
        if let Some(known) = self.looked.borrow().as_ref().and_then(|l| l.forms) {
            return Ok(known);
        }
        let forms = ["\u{e4}".as_bytes(), "a\u{308}".as_bytes()];
        let one = Asked::at(&self.root)?.grouped(forms.into_iter())?.len() == 1;
        self.looked.borrow_mut().get_or_insert_default().forms = Some(one);
        Ok(one)
    }

    /// The paths `tracked`, kept to be asked whose file a name reaches.
    /// None is kept where the file system takes no two names for one:
    /// it tells case apart, and the forms of a name.
    pub(in crate::native) fn whose<'p>(
        &self,
        tracked: impl Iterator<Item = &'p BString>,
    ) -> Res<Whose> {
        let mut whose = Whose {
            folds: self.folds()?,
            ..Whose::default()
        };
        let mut tracked = tracked.peekable();
        if !whose.folds && (tracked.peek().is_none() || !self.forms_one()?) {
            return Ok(whose);
        }
        for path in tracked {
            match whose.folds && path.is_ascii() {
                true => {
                    let lowered = whose.lowered.entry(path.to_ascii_lowercase());
                    lowered.or_default().push(path.clone());
                }
                false => whose.rest.push(path.clone()),
            }
        }
        Ok(whose)
    }

    /// [`whose`](Self::whose) of those among `tracked` that one of the
    /// paths `of` may be another spelling of: no other is ever asked
    /// about, and none is kept. Told apart by its case, a plain name is
    /// one with none but a name of other letters: where there is none
    /// of those on either side, nothing is kept or asked.
    pub(in crate::native) fn whose_near<'p>(
        &self,
        of: &[&BString],
        tracked: impl Iterator<Item = &'p BString>,
    ) -> Res<Whose> {
        let folds = self.folds()?;
        let wide = of.iter().any(|path| !path.is_ascii());
        let plain: HashSet<u64> = match folds {
            true => of.iter().map(|path| lowered(path)).collect(),
            false => HashSet::new(),
        };
        let near = |path: &&BString| match path.is_ascii() {
            true => wide || plain.contains(&lowered(path)),
            false => true,
        };
        self.whose(tracked.filter(near))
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
        // no file is looked at for a name that is no other's spelling
        let near = whose.near(path);
        let there = match near.is_empty() {
            true => None,
            false => self.file_there(path)?,
        };
        let Some(there) = there else {
            return Ok(None);
        };
        for other in near {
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

    /// Adds to `unseen` each path of `whose` that `path` may be another
    /// spelling of, where neither has a file to tell by.
    fn unseen_near(
        &self,
        path: &BString,
        whose: &mut Whose,
        unseen: &mut Vec<(BString, BString)>,
    ) -> Res<()> {
        let near = whose.near(path);
        if near.is_empty() || self.file_there(path)?.is_some() {
            return Ok(());
        }
        for other in near {
            if self.file_of(&other, whose)?.is_none() {
                unseen.push((path.clone(), other));
            }
        }
        Ok(())
    }

    /// Refuses the checkout that brings one of the paths `new`, which
    /// the index has not, where no file is, and one of the paths `stay`
    /// that it keeps is the same path to the file system and has no
    /// file either: its file is gone, and that is not staged. The file
    /// written at the one would be the file of the other.
    pub(in crate::native) fn ensure_none_unseen<'p>(
        &self,
        new: impl Iterator<Item = &'p BString>,
        stay: impl Iterator<Item = &'p BString>,
    ) -> Res<()> {
        let new: Vec<&BString> = new.collect();
        let mut whose = self.whose_near(&new, stay)?;
        let mut unseen = Vec::new();
        for path in new {
            self.unseen_near(path, &mut whose, &mut unseen)?;
        }
        match self.asked_one(&unseen)? {
            Some((path, other)) => Err(folded::refused_as_one_file(path, other)),
            None => Ok(()),
        }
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
        let held = coming.held.iter().copied();
        let kept = held.clone().filter(|path| had.contains(path));
        let come = coming.come.iter().map(|(path, _)| *path);
        let new = held.chain(come.clone()).filter(|path| !had.contains(path));
        let new: BTreeSet<&BString> = new.collect();
        let touched = come.chain(coming.leave.iter().copied());
        let touched: Vec<&BString> = touched.filter(|path| had.contains(path)).collect();
        let asked: Vec<&BString> = new.iter().chain(&touched).copied().collect();
        let mut whose = self.whose_near(&asked, kept)?;
        let mut unseen = Vec::new();
        for path in new {
            if let Some(other) = self.sharing(path, &mut whose)? {
                return Err(folded::refused_as_one_file(path, &other));
            }
            self.unseen_near(path, &mut whose, &mut unseen)?;
        }
        if let Some((path, other)) = self.asked_one(&unseen)? {
            return Err(folded::refused_as_one_file(path, other));
        }
        for path in touched {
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
        let changed: Vec<&BString> = changed.collect();
        let mut whose = self.whose_near(&changed, stay)?;
        for path in changed {
            if let Some(other) = self.sharing(path, &mut whose)? {
                return Err(folded::refused_as_shared(path, &other));
            }
        }
        Ok(())
    }
}
