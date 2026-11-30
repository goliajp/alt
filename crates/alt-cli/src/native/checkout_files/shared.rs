//! Whose file a name reaches: on a file system that takes two names for
//! one, a path that is to be written may be the file of another tracked
//! path under another spelling. Nothing is written there: the two paths
//! are one file, and a tree that holds both cannot stand.

use std::collections::HashSet;

use super::apart::{Coming, Respelled, one_name};
use super::asked::Asked;
use super::asking::Asking;
use super::names::{Met, Names, worth};
use super::*;

/// Some tracked paths, kept so that those a name may be another spelling
/// of are found without the file system: only they are looked at.
#[derive(Default)]
pub(in crate::native) struct Whose {
    names: Names,
}

impl NativeRepo<'_> {
    /// Whether the file system the root of the tree is on takes a name
    /// whose letters are put together and the same name with them taken
    /// apart for one name: asked of it, once for a checkout, with a
    /// letter that has been of two forms as long as there have been
    /// forms. It holds of a tree nothing is in yet; a directory of a
    /// tree that is there is asked itself.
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
    /// Nothing is asked of the file system here: which of them a name
    /// is another spelling of is told by the files the two reach.
    pub(in crate::native) fn whose<'p>(
        &self,
        tracked: impl Iterator<Item = &'p BString>,
    ) -> Res<Whose> {
        Ok(Whose {
            names: Names::of(tracked),
        })
    }

    /// [`whose`](Self::whose) of those among `tracked` that one of the
    /// paths `of` may be another spelling of: no other is ever asked
    /// about, and none is kept.
    pub(in crate::native) fn whose_near<'p>(
        &self,
        of: &[&BString],
        tracked: impl Iterator<Item = &'p BString>,
    ) -> Res<Whose> {
        self.whose(worth(of, tracked).into_iter())
    }

    /// The path among those of `whose` that has the file `path` reaches
    /// by another spelling of its name, or of a directory above it. Two
    /// names a directory lists are two links to a file, each a name of
    /// its own, and no spellings of one. No file is looked at for a
    /// name that is no other's spelling.
    pub(in crate::native) fn sharing(
        &self,
        path: &BString,
        whose: &mut Whose,
    ) -> Res<Option<BString>> {
        let met = whose.names.meets(path, &mut Asking::of_files(self))?;
        Ok(met.into_iter().find_map(|met| match met {
            Met::One(other) => Some(other.clone()),
            Met::Across(_) => None,
        }))
    }

    /// Refuses the command that brings the paths `coming.new`, which
    /// the index has not, where one of them is here the name of a path
    /// that stays: the two are one file, or one is a file where the
    /// other needs a directory. Every name of a path that comes which
    /// may be another spelling of a name that stays is asked of the
    /// file system, whatever is at it or is not: a file, a directory,
    /// a link, the directory of a submodule, or nothing where the file
    /// of the path that stays is gone. A name that is near no other is
    /// asked nothing.
    pub(in crate::native) fn ensure_names_apart(
        &self,
        coming: &Coming,
        asking: &mut Asking,
    ) -> Res<()> {
        match self.brought_onto(coming, asking)? {
            Some((path, other, true)) => Err(folded::refused_as_one_file(path, &other)),
            Some((path, other, false)) => Err(one_name(path, &other)),
            None => Ok(()),
        }
    }

    /// The first path `coming.new` brings that is here the name of a
    /// path that stays, with that path, and whether the two are one
    /// file: where not, one is a file where the other needs a directory.
    fn brought_onto<'c>(
        &self,
        coming: &Coming<'c>,
        asking: &mut Asking,
    ) -> Res<Option<(&'c BString, BString, bool)>> {
        if coming.new.is_empty() {
            return Ok(None);
        }
        let gone: HashSet<&BString> = coming.new.iter().chain(&coming.leave).copied().collect();
        let stay = coming.held.iter().copied();
        let stay = worth(&coming.new, stay.filter(|path| !gone.contains(path)));
        let mut names = Names::of(stay.into_iter());
        if names.is_empty() {
            return Ok(None);
        }
        for path in &coming.new {
            match names.meets(path, asking)?.first() {
                Some(Met::One(other)) => return Ok(Some((*path, (*other).clone(), true))),
                Some(Met::Across(other)) => return Ok(Some((*path, (*other).clone(), false))),
                None => {}
            }
        }
        Ok(None)
    }

    /// [`brought_onto`](Self::brought_onto) for the command that asks
    /// the file system nothing else.
    pub(in crate::native) fn brought_beside<'c>(
        &self,
        coming: &Coming<'c>,
    ) -> Res<Option<(&'c BString, BString, bool)>> {
        self.brought_onto(coming, &mut Asking::new(self))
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
        let come = coming.come.iter().map(|(path, _)| *path);
        let touched = come.chain(coming.leave.iter().copied());
        let touched: Vec<&BString> = touched.filter(|path| had.contains(path)).collect();
        let mut asking = Asking::new(self);
        self.ensure_names_apart(coming, &mut asking)?;
        let mut whose = self.whose_near(&touched, kept)?;
        for path in touched {
            if let Some(other) = self.sharing(path, &mut whose)? {
                return Err(folded::refused_as_shared(path, &other));
            }
        }
        let respelled = self.respelled_of(coming, &mut asking)?;
        self.ensure_new_apart(coming)?;
        Ok(respelled)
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
