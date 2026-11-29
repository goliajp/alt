//! A directory in the way of a file a checkout brings: what it holds
//! decides whether it gives way.

use std::collections::{HashMap, HashSet};

use super::super::*;
use super::holds_untracked;

/// The files of the working tree that are not ignored, read when the first
/// directory standing in a file's way has to be judged: by their paths,
/// and by which file each is to the file system.
#[derive(Default)]
pub(in crate::native) struct Visible {
    paths: Option<HashSet<BString>>,
    files: Option<HashMap<(u64, u64), BString>>,
}

/// What a file found in the working tree is to the checkout that meets it.
#[derive(PartialEq, Eq)]
enum Found {
    /// the file of a tracked path, under whatever spelling
    Tracked,
    /// a file nothing tracks and nothing ignores
    Untracked,
    Ignored,
}

/// What stands, tracked by nothing, where a checkout brings its paths.
#[derive(Default)]
pub(in crate::native) struct Standing {
    /// the files that are not ignored: they stop the checkout
    pub(in crate::native) files: Vec<BString>,
    /// the directories that hold such files, where a file comes
    pub(in crate::native) directories: Vec<BString>,
    /// the ignored files where a path that comes needs a directory: they
    /// give way, as in git
    pub(in crate::native) given_way: Vec<BString>,
}

impl Standing {
    pub(in crate::native) fn gives_way(&self, path: &[u8]) -> bool {
        self.given_way.iter().any(|given| given.as_slice() == path)
    }
}

impl NativeRepo<'_> {
    /// What the file found at `found`, a path that is not `tracked`, is.
    fn found(
        &self,
        found: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        visible: &mut Visible,
    ) -> Res<Found> {
        if visible.paths.is_none() {
            let scan = self.scan_tree(&self.index()?)?;
            visible.paths = Some(scan.into_iter().map(|w| w.path).collect());
        }
        let paths = visible.paths.as_ref().expect("just filled");
        if paths.contains(found) {
            return Ok(Found::Untracked);
        }
        if visible.files.is_none() {
            let mut files = HashMap::new();
            for seen in paths {
                if let Some(file) = self.file_there(seen)? {
                    files.insert(file, seen.clone());
                }
            }
            visible.files = Some(files);
        }
        let files = visible.files.as_ref().expect("just filled");
        Ok(
            match self.file_there(found)?.and_then(|file| files.get(&file)) {
                Some(seen) if tracked(seen) => Found::Tracked,
                Some(_) => Found::Untracked,
                None => Found::Ignored,
            },
        )
    }

    /// The ignored files in the directory at `path`, which is about to
    /// become a file: they go with the directory, as in git; `None` where
    /// it holds an untracked file that is not ignored. A file
    /// found beneath `path` may be one the scan of the tree names by
    /// another spelling, where the file system takes the two for one
    /// name: it is that file, tracked or not, and not an ignored one.
    fn ignored_beneath(
        &self,
        path: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        visible: &mut Visible,
    ) -> Res<Option<Vec<BString>>> {
        let mut ignored = Vec::new();
        for found in self.files_beneath(path)? {
            if tracked(&found) {
                continue;
            }
            match self.found(&found, tracked, visible)? {
                Found::Tracked => {}
                Found::Untracked => return Ok(None),
                Found::Ignored => ignored.push(found),
            }
        }
        Ok(Some(ignored))
    }

    /// [`ignored_beneath`](Self::ignored_beneath), refused where the
    /// directory holds an untracked file that is not ignored.
    pub(in crate::native) fn ignored_in_the_way(
        &self,
        path: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        visible: &mut Visible,
    ) -> Res<Vec<BString>> {
        let ignored = self.ignored_beneath(path, tracked, visible)?;
        ignored.ok_or_else(|| holds_untracked(path))
    }

    /// What stands where the paths `come`, none of them a submodule, are
    /// to be files: at the path, or above it where it needs directories.
    /// `tracked` are the paths the index has, and `leaving` those of them
    /// that go, whose files a path may reach by another spelling.
    pub(in crate::native) fn standing_where<'p>(
        &self,
        come: impl Iterator<Item = &'p BString>,
        tracked: &dyn Fn(&[u8]) -> bool,
        leaving: &[&BString],
        visible: &mut Visible,
    ) -> Res<Standing> {
        let mut standing = Standing::default();
        for path in come.filter(|path| !tracked(path.as_slice())) {
            // a file above the path is what stands there
            let at = match self.steps_above(path)? {
                Err(step) => step,
                Ok(_) => path.clone(),
            };
            if tracked(at.as_slice()) {
                continue;
            }
            let above = at != *path;
            let known = |list: &[BString]| list.contains(&at);
            if known(&standing.files) || known(&standing.given_way) {
                continue;
            }
            match self.abs(&at)?.symlink_metadata() {
                Ok(m) if m.is_dir() => {
                    if self.ignored_beneath(&at, tracked, visible)?.is_none() {
                        standing.directories.push(at);
                    }
                }
                Ok(_) if !above && self.respells(&at, leaving.iter().copied())? => {}
                Ok(_) => match self.found(&at, tracked, visible)? {
                    Found::Untracked => standing.files.push(at),
                    Found::Ignored if above => standing.given_way.push(at),
                    Found::Ignored | Found::Tracked => {}
                },
                Err(_) => {}
            }
        }
        Ok(standing)
    }
}
