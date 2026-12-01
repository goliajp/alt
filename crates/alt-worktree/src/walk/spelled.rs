//! A name the index has that its directory does not list, and reaches a
//! file by all the same: where the file system takes two names for one,
//! the listing has that file under another.

use std::collections::HashMap;
use std::io;

use super::Walk;
use crate::fsdir::{DirFd, Kind, Listing, kind_of};

/// A file, to the file system.
type File = (u64, u64);

/// What is found out of a listing where a name is missed in it and
/// reaches a file all the same, once for all such names there: which of
/// its entries each file is, among those with a letter beyond the plain
/// ones and among the others.
#[derive(Default)]
pub(super) struct Reached {
    files: [Option<HashMap<File, Vec<usize>>>; 2],
}

impl Reached {
    /// The entries of `names` that are `file`: of those with a letter
    /// beyond the plain ones where `wide` says so, and else of the
    /// others. Each entry of the kind is looked at once.
    fn entries(
        &mut self,
        fd: &DirFd,
        names: &Listing,
        wide: bool,
        file: File,
    ) -> io::Result<&[usize]> {
        let kind = &mut self.files[usize::from(wide)];
        if kind.is_none() {
            let mut by: HashMap<File, Vec<usize>> = HashMap::new();
            for item in (0..names.len()).filter(|item| names.name(*item).is_ascii() != wide) {
                if let Some(stat) = fd.stat(names.c_name(item))? {
                    by.entry((stat.dev, stat.ino)).or_default().push(item);
                }
            }
            *kind = Some(by);
        }
        let entries = kind.as_ref().and_then(|by| by.get(&file));
        Ok(entries.map_or(&[], Vec::as_slice))
    }
}

impl Walk<'_> {
    /// Where the directory takes two names for one: the name the
    /// listing has for what `name` reaches there, a directory or not as
    /// `dir` says. The directory itself tells whether it does, by `name`
    /// reaching a file it does not list so, and which name it is, by the
    /// file the two reach: nothing is taken from how the root of the
    /// tree takes names.
    pub(super) fn spelled(
        &self,
        fd: &DirFd,
        names: &Listing,
        name: &[u8],
        dir: bool,
        reached: &mut Reached,
    ) -> io::Result<Option<usize>> {
        let at = std::ffi::CString::new(name).map_err(io::Error::other)?;
        let Some(stat) = fd.stat(&at)? else {
            return Ok(None);
        };
        if (kind_of(stat.mode) == Kind::Dir) != dir {
            return Ok(None);
        }
        // a file may be that of two paths of the index at once, and so
        // may a directory
        let mut first: Option<usize> = None;
        for wide in [true, false] {
            let entries = reached.entries(fd, names, wide, (stat.dev, stat.ino))?;
            let entries = entries.iter().copied();
            let of_kind = entries.filter(|item| (names.kind(*item) == Kind::Dir) == dir);
            first = first.into_iter().chain(of_kind).min();
        }
        Ok(first)
    }
}
