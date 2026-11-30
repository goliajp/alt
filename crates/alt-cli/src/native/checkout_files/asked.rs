//! The directory a command asks the file system in which names are one
//! name: in `.alt` where that is a directory, and else in the working
//! tree itself, under a name that scans pass over and no path may have.

use std::collections::HashMap;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;

use alt_worktree::NAMES_ASKED;

use super::*;

/// A directory to ask the file system in which names are one name. It
/// is this command's alone while it is asked in: another command that
/// asks in the same place waits.
pub(super) struct Asked {
    dir: PathBuf,
    _held: std::fs::File,
}

/// Where the tree at `root` is asked about: in `.alt` where that is a
/// directory, and else in the tree itself.
fn place(root: &Path) -> PathBuf {
    let control = root.join(".alt");
    match control.is_dir() {
        true => control.join("names-asked"),
        false => root.join(NAMES_ASKED),
    }
}

/// The lock of the place a command asks in: a file beside a place in
/// the control directory, and else the directory the place is made in.
fn held(dir: &Path) -> Res<std::fs::File> {
    let above = dir.parent().ok_or("the directory to ask in has no name")?;
    let file = match dir.file_name().is_some_and(|name| name == NAMES_ASKED) {
        true => std::fs::File::open(above)?,
        false => std::fs::File::create(dir.with_extension("lock"))?,
    };
    loop {
        match alt_os::sys::flock(&file, alt_os::sys::LOCK_EX) {
            Ok(()) => return Ok(file),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
}

impl Asked {
    /// An empty directory where names fold as they do in the tree at
    /// `root`; one left by a command cut short is cleared first.
    pub(super) fn at(root: &Path) -> Res<Self> {
        Self::made(place(root))
    }

    /// An empty directory where names are taken as they are in `within`,
    /// a directory of the tree at `root`: the one the root is asked in
    /// where that is on the same volume, and else one in `within`.
    pub(super) fn on(root: &Path, within: &Path) -> Res<Self> {
        let place = place(root);
        let volume = |dir: &Path| dir.symlink_metadata().map(|found| found.dev());
        let above = place
            .parent()
            .ok_or("the directory to ask in has no name")?;
        match volume(above)? == volume(within)? {
            true => Self::made(place),
            false => Self::made(within.join(NAMES_ASKED)),
        }
    }

    fn made(dir: PathBuf) -> Res<Self> {
        let held = held(&dir)?;
        match left_there(&dir)? {
            Some(true) => std::fs::remove_dir_all(&dir)?,
            Some(false) => {
                let why = format!(
                    "'{}' is taken here by a name the file system takes for the same: the directory alt asks the file system in cannot be made beside it",
                    dir.display()
                );
                return Err(crate::machine::Failure::refusal("precondition_failed", why).into());
            }
            None => {}
        }
        std::fs::create_dir(&dir)?;
        Ok(Asked { dir, _held: held })
    }

    /// `names` in groups of those that are one name here.
    pub(super) fn grouped<'n>(
        &self,
        names: impl Iterator<Item = &'n [u8]>,
    ) -> Res<Vec<Vec<&'n [u8]>>> {
        let mut groups: Vec<Vec<&[u8]>> = Vec::new();
        let mut of: HashMap<u64, usize> = HashMap::new();
        let mut made = Vec::new();
        for name in names {
            let path = self.dir.join(std::ffi::OsStr::from_bytes(name));
            let file = match path.symlink_metadata() {
                Ok(found) => found.ino(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let file = std::fs::File::create(&path)?.metadata()?.ino();
                    made.push(path);
                    file
                }
                Err(e) => return Err(e.into()),
            };
            let at = *of.entry(file).or_insert(groups.len());
            if at == groups.len() {
                groups.push(Vec::new());
            }
            groups[at].push(name);
        }
        crash_point!("names asked");
        for path in made {
            std::fs::remove_file(path)?;
        }
        Ok(groups)
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.dir);
    }
}

/// Removes the directory a command cut short left in the working tree
/// at `root`.
pub(in crate::native) fn clear_left(root: &Path) -> Res<()> {
    let dir = root.join(NAMES_ASKED);
    if left_there(&dir)? == Some(true) {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// What is at `dir`, the directory to ask in: `None` where nothing is,
/// and else whether its directory lists it under this very name. What
/// the file system reaches by the name but lists under another is not
/// what a command left: it is somebody's, and stays.
fn left_there(dir: &Path) -> Res<Option<bool>> {
    if dir.symlink_metadata().is_err() {
        return Ok(None);
    }
    let (above, name) = (dir.parent(), dir.file_name());
    let (above, name) = above
        .zip(name)
        .ok_or("the directory to ask in has no name")?;
    for entry in std::fs::read_dir(above)? {
        if entry?.file_name() == name {
            return Ok(Some(true));
        }
    }
    Ok(Some(false))
}

/// Whether names that differ in case are one name in the directory
/// `root`, which has no `.alt` yet to tell by.
pub(super) fn folds_in(root: &Path) -> Res<bool> {
    let asked = Asked::at(root)?;
    let name = asked
        .dir
        .file_name()
        .ok_or("the directory to ask in has no name")?;
    let other = name.as_bytes().to_ascii_uppercase();
    let other = asked
        .dir
        .with_file_name(std::ffi::OsStr::from_bytes(&other));
    Ok(other.symlink_metadata().is_ok())
}
