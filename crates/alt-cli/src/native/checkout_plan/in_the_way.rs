//! What stands, tracked by nothing, where a checkout brings a path: the
//! ignore rules are asked of it, and only what they hide gives way.

use std::collections::HashMap;

use super::super::checkout_files::{Listed, names_control_directory};
use super::super::*;
use super::holds_untracked;

/// The ignore rules a checkout asks of what it finds in its way, each
/// ignore file read once.
pub(in crate::native) struct Rules<'r> {
    hidden: alt_worktree::Hidden<'r>,
    /// which file each tracked path is, read where names fold
    tracked: Option<HashMap<(u64, u64), BString>>,
    listed: Listed,
}

/// What a file found in the working tree is to the checkout that meets it.
#[derive(PartialEq, Eq)]
enum Found {
    /// the file of a tracked path, under another spelling
    Tracked,
    /// a file nothing tracks and no rule hides
    Untracked,
    Ignored,
}

/// What stands, tracked by nothing, where a checkout brings its paths.
#[derive(Default, Clone)]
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

/// What was found standing where the paths `come` with those `leaving`:
/// one checkout asks more than once, and looks once.
pub(in crate::native) struct Looked {
    come: Vec<BString>,
    leaving: Vec<BString>,
    standing: Standing,
}

impl NativeRepo<'_> {
    pub(in crate::native) fn rules(&self) -> Res<Rules<'_>> {
        let excludes = self.exclude_files(&self.settings()?)?;
        let excludes: Vec<&Path> = excludes.iter().map(PathBuf::as_path).collect();
        Ok(Rules {
            hidden: alt_worktree::Hidden::new(&self.root, &excludes)?,
            tracked: None,
            listed: Listed::default(),
        })
    }

    /// Whether the file at `found` is that of a `tracked` path which the
    /// file system reaches by this spelling too. Two names a directory
    /// lists are two links, and no spellings of one name.
    fn spells_tracked(
        &self,
        found: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'_>,
    ) -> Res<bool> {
        if !self.folds()? {
            return Ok(false);
        }
        if rules.tracked.is_none() {
            let mut files = HashMap::new();
            for entry in self.index()?.entries {
                if tracked(&entry.path)
                    && let Some(file) = self.file_there(&entry.path)?
                {
                    files.insert(file, entry.path);
                }
            }
            rules.tracked = Some(files);
        }
        let files = rules.tracked.as_ref().expect("just filled");
        let Some(other) = self.file_there(found)?.and_then(|file| files.get(&file)) else {
            return Ok(false);
        };
        let other = other.clone();
        Ok(self.spelled_otherwise(found, &mut rules.listed)?
            || self.spelled_otherwise(&other, &mut rules.listed)?)
    }

    /// What the file found at `found`, a path that is not `tracked`, is:
    /// ignored where a rule says so, and untracked otherwise. What lies
    /// in the control directory of a repository beneath this one is
    /// never ignored: no checkout records or removes it.
    fn found(
        &self,
        found: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'_>,
    ) -> Res<Found> {
        if found.split(|b| *b == b'/').any(names_control_directory) {
            return Ok(Found::Untracked);
        }
        if self.spells_tracked(found, tracked, rules)? {
            return Ok(Found::Tracked);
        }
        Ok(match rules.hidden.by(found)? {
            Some(_) => Found::Ignored,
            None => Found::Untracked,
        })
    }

    /// The ignored files in the directory at `path`, which is about to
    /// become a file: they go with the directory, as in git; `None` where
    /// it holds an untracked file that is not ignored, or a repository.
    fn ignored_beneath(
        &self,
        path: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'_>,
    ) -> Res<Option<Vec<BString>>> {
        let mut ignored = Vec::new();
        for found in self.files_beneath(path)? {
            if tracked(&found) {
                continue;
            }
            match self.found(&found, tracked, rules)? {
                Found::Tracked => {}
                Found::Untracked => return Ok(None),
                Found::Ignored => ignored.push(found),
            }
        }
        // a control directory that holds no file is one all the same
        let hollow = self.empty_beneath(path)?;
        let control = |dir: &BString| dir.split(|b| *b == b'/').any(names_control_directory);
        Ok((!hollow.iter().any(control)).then_some(ignored))
    }

    /// [`ignored_beneath`](Self::ignored_beneath), refused where the
    /// directory holds an untracked file that is not ignored.
    pub(in crate::native) fn ignored_in_the_way(
        &self,
        path: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'_>,
    ) -> Res<Vec<BString>> {
        let ignored = self.ignored_beneath(path, tracked, rules)?;
        ignored.ok_or_else(|| holds_untracked(path))
    }

    /// What stands where the paths `come`, none of them a submodule, are
    /// to be files: at the path, or above it where it needs directories.
    /// `tracked` are the paths the index has, and `leaving` those of them
    /// that go, whose files a path may reach by another spelling. Asked
    /// again of the same paths before anything is written, it is what
    /// was found the first time.
    pub(in crate::native) fn standing_where<'p>(
        &self,
        come: impl Iterator<Item = &'p BString>,
        tracked: &dyn Fn(&[u8]) -> bool,
        leaving: &[&BString],
    ) -> Res<Standing> {
        let come: Vec<BString> = come.filter(|path| !tracked(path)).cloned().collect();
        let leaving: Vec<BString> = leaving.iter().map(|path| (*path).clone()).collect();
        if let Some(looked) = self.looked.borrow().as_ref()
            && looked.come == come
            && looked.leaving == leaving
        {
            return Ok(looked.standing.clone());
        }
        let standing = self.look_where(&come, tracked, &leaving)?;
        *self.looked.borrow_mut() = Some(Looked {
            come,
            leaving,
            standing: standing.clone(),
        });
        Ok(standing)
    }

    fn look_where(
        &self,
        come: &[BString],
        tracked: &dyn Fn(&[u8]) -> bool,
        leaving: &[BString],
    ) -> Res<Standing> {
        let mut rules = self.rules()?;
        let mut standing = Standing::default();
        for path in come {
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
                    if self.ignored_beneath(&at, tracked, &mut rules)?.is_none() {
                        standing.directories.push(at);
                    }
                }
                Ok(_) if !above && self.respells(&at, leaving.iter())? => {}
                Ok(_) => match self.found(&at, tracked, &mut rules)? {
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
