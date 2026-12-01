//! Paths that come together and meet each other: names of one directory
//! that the file system takes for one, a file among them. Nothing of
//! them is on disk to tell by, so the names themselves are asked about.

use std::collections::BTreeMap;

use super::apart::{Coming, one_name};
use super::asked::Asked;
use super::asking::Asking;
use super::near::{alike, to_ask};
use super::*;

/// Names of one directory that the file system takes for one, a file
/// among them: the paths that are such files, and the paths beneath such
/// names, as indexes into the paths asked about.
pub(super) struct Clash {
    pub(super) files: Vec<usize>,
    pub(super) beneath: Vec<usize>,
}

/// How the names of a directory are told into those that are one name.
pub(super) enum Told<'t, 'r, 'a> {
    /// in a tree nothing is in yet, by the volume its root is on,
    /// which folds case or does not
    Fresh(Asking<'r, 'a>, bool, Option<Asked>),
    /// in a tree that is there, each directory by the volume it is on
    There(&'t mut Asking<'r, 'a>),
}

impl Told<'_, '_, '_> {
    /// `names`, which are those of the directory at `dir`, in groups of
    /// those that are one name there.
    fn groups<'n>(&mut self, dir: &[u8], names: Vec<&'n [u8]>) -> Res<Vec<Vec<&'n [u8]>>> {
        let ask = match self {
            Told::Fresh(_, folds, _) => to_ask(names.iter().copied(), *folds),
            Told::There(asking) => {
                // no volume is asked of names none of which is near another
                let near = alike(names.iter().copied());
                match near.len() > 1 && asking.takes(dir)?.any() {
                    true => to_ask(near.into_iter(), asking.takes(dir)?.folds),
                    false => Vec::new(),
                }
            }
        };
        let alone = names.iter().copied().filter(|name| !ask.contains(name));
        let mut groups: Vec<Vec<&[u8]>> = alone.map(|name| vec![name]).collect();
        if ask.len() < 2 {
            groups.extend(ask.into_iter().map(|name| vec![name]));
            return Ok(groups);
        }
        groups.extend(match self {
            Told::Fresh(asking, _, asked) => {
                if asked.is_none() {
                    *asked = Some(asking.place()?);
                }
                asked
                    .as_ref()
                    .expect("just made")
                    .grouped(ask.into_iter())?
            }
            Told::There(asking) => asking.grouped(dir, ask)?,
        });
        Ok(groups)
    }
}

/// Sorts `items`, each the rest of a path below the directory `dir` and
/// the index of the path, by the name they begin with, and tells in
/// `clashes` where names that are one name have a file among them.
fn sort(
    dir: &[u8],
    items: Vec<(&[u8], usize)>,
    told: &mut Told,
    clashes: &mut Vec<Clash>,
) -> Res<()> {
    type Named<'p> = (Option<usize>, Vec<(&'p [u8], usize)>);
    let mut names: BTreeMap<&[u8], Named> = BTreeMap::new();
    for (rest, index) in items {
        match rest.iter().position(|b| *b == b'/') {
            Some(at) => {
                let below = &mut names.entry(&rest[..at]).or_default().1;
                below.push((&rest[at + 1..], index));
            }
            None => names.entry(rest).or_default().0 = Some(index),
        }
    }
    for group in told.groups(dir, names.keys().copied().collect())? {
        let files: Vec<usize> = group.iter().filter_map(|name| names[name].0).collect();
        let below: Vec<(&[u8], usize)> = group
            .iter()
            .flat_map(|name| names[name].1.clone())
            .collect();
        if group.len() > 1 && !files.is_empty() {
            let beneath = below.iter().map(|(_, index)| *index).collect();
            clashes.push(Clash { files, beneath });
        } else if !below.is_empty() {
            let within = match dir.is_empty() {
                true => group[0].to_vec(),
                false => [dir, b"/", group[0]].concat(),
            };
            sort(&within, below, told, clashes)?;
        }
    }
    Ok(())
}

impl NativeRepo<'_> {
    fn clashes_told(&self, paths: &[&BString], told: &mut Told) -> Res<Vec<Clash>> {
        let items = paths.iter().enumerate();
        let items = items
            .map(|(index, path)| (path.as_slice(), index))
            .collect();
        let mut clashes = Vec::new();
        sort(b"", items, told, &mut clashes)?;
        Ok(clashes)
    }

    /// The clashes among `paths`, which are in the order of an index,
    /// in a tree nothing is in yet, on a file system that `folds` case
    /// or does not.
    pub(super) fn clashes(&self, paths: &[&BString], folds: bool) -> Res<Vec<Clash>> {
        self.clashes_told(paths, &mut Told::Fresh(Asking::new(self), folds, None))
    }

    /// Refuses a checkout that brings two paths of which one is a file
    /// where the other, to the file system, has a file or a directory of
    /// the same name.
    pub(in crate::native) fn ensure_new_apart(&self, coming: &Coming) -> Res<()> {
        let mut asking = Asking::new(self);
        self.new_apart(coming, &mut Told::There(&mut asking))
    }

    /// Whether the file system the root of the tree is on takes any two
    /// names for one, of which one may be among `paths`: it folds case,
    /// or a path has a letter beyond the plain ones and the forms of a
    /// name are one to it. For a tree nothing is in yet, which is on
    /// that file system whole.
    pub(super) fn may_meet<'p>(&self, mut paths: impl Iterator<Item = &'p BString>) -> Res<bool> {
        let takes = Asking::new(self).takes(b"")?;
        Ok(takes.folds || (takes.forms && paths.any(|path| !path.is_ascii())))
    }

    /// [`ensure_new_apart`](Self::ensure_new_apart) in a tree nothing is
    /// in yet, whose root `folds` case or does not.
    pub(super) fn new_apart_fresh(&self, coming: &Coming, folds: bool) -> Res<()> {
        self.new_apart(coming, &mut Told::Fresh(Asking::new(self), folds, None))
    }

    fn new_apart(&self, coming: &Coming, told: &mut Told) -> Res<()> {
        let paths: Vec<&BString> = coming.come.iter().map(|(path, _)| *path).collect();
        match self.clashes_told(&paths, told)?.first() {
            Some(clash) => {
                let file = paths[clash.files[0]];
                let others = clash.files[1..].iter().chain(&clash.beneath);
                let other = paths[*others.min().expect("a clash is of two names")];
                Err(one_name(file, other))
            }
            None => Ok(()),
        }
    }
}
