//! What stands, tracked by nothing, where a checkout brings a path: the
//! ignore rules are asked of it, and only what they hide gives way.

use std::collections::HashMap;

use super::super::checkout_files::{Listed, Whose, names_control_directory};
use super::super::*;
use super::holds_untracked;
use super::standing::{Found, Standing, There};

/// The ignore rules a checkout asks of what it finds in its way, each
/// ignore file read once, and none before something is found there.
pub(in crate::native) struct Rules<'r> {
    hidden: Option<alt_worktree::Hidden<'r>>,
    /// which file each tracked path is, read when a file is found
    tracked: Option<Whose>,
    listed: Listed,
}

/// What one checkout found in its way: it asks more than once, and
/// looks once.
#[derive(Default)]
pub(in crate::native) struct Looked {
    /// the paths that come, those leaving, and what stood there
    asked: Option<(Vec<BString>, Vec<BString>, Standing)>,
    /// the ignored files in each directory that is to become a file;
    /// none where it holds what does not give way
    beneath: HashMap<BString, Option<Vec<BString>>>,
    /// what the file system told of names
    pub(in crate::native) names: super::super::checkout_files::Known,
}

impl Looked {
    /// Nothing found yet but what the file system told of names.
    pub(in crate::native) fn of_names(names: super::super::checkout_files::Known) -> Looked {
        Looked {
            names,
            ..Looked::default()
        }
    }
}

impl NativeRepo<'_> {
    pub(in crate::native) fn rules(&self) -> Rules<'_> {
        Rules {
            hidden: None,
            tracked: None,
            listed: Listed::default(),
        }
    }

    /// Whether a rule hides `found`, asked by the name its directory
    /// lists it under: a rule is held against that name, as a scan holds
    /// it, and not against another spelling a path that comes reaches the
    /// file by. The settings and the ignore files outside the working
    /// tree are read when the first file is asked of.
    pub(in crate::native) fn rule_hides<'r>(
        &'r self,
        found: &BString,
        rules: &mut Rules<'r>,
    ) -> Res<bool> {
        if rules.hidden.is_none() {
            let excludes = self.exclude_files(&self.settings()?)?;
            let excludes: Vec<&Path> = excludes.iter().map(PathBuf::as_path).collect();
            rules.hidden = Some(alt_worktree::Hidden::new(&self.root, &excludes)?);
        }
        let hidden = rules.hidden.as_mut().expect("just made");
        let found = self.as_listed(found, &mut rules.listed)?;
        Ok(hidden.by(&found)?.is_some())
    }

    /// Whether the file at `found` is that of a `tracked` path which the
    /// file system reaches by this spelling too.
    fn spells_tracked(
        &self,
        found: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'_>,
    ) -> Res<bool> {
        if rules.tracked.is_none() {
            let index = self.index()?;
            let paths = index.entries.iter().map(|e| &e.path);
            rules.tracked = Some(self.whose(paths.filter(|path| tracked(path)))?);
        }
        let whose = rules.tracked.as_mut().expect("just filled");
        Ok(self.sharing(found, whose)?.is_some())
    }

    /// What the file found at `found`, a path that is not `tracked`, is:
    /// ignored where a rule says so, and untracked otherwise. What lies
    /// in the control directory of a repository beneath this one is
    /// never ignored: no checkout records or removes it.
    fn found<'r>(
        &'r self,
        found: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'r>,
    ) -> Res<Found> {
        if found.split(|b| *b == b'/').any(names_control_directory) {
            return Ok(Found::Untracked);
        }
        if self.spells_tracked(found, tracked, rules)? {
            return Ok(Found::Tracked);
        }
        Ok(match self.rule_hides(found, rules)? {
            true => Found::Ignored,
            false => Found::Untracked,
        })
    }

    /// The ignored files in the directory at `path`, which is about to
    /// become a file: they go with the directory, as in git; `None` where
    /// it holds an untracked file that is not ignored, or a repository.
    /// The directory is walked once for a checkout, whoever asks.
    fn ignored_beneath<'r>(
        &'r self,
        path: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'r>,
    ) -> Res<Option<Vec<BString>>> {
        let looked = self.looked.borrow();
        if let Some(known) = looked.as_ref().and_then(|looked| looked.beneath.get(path)) {
            return Ok(known.clone());
        }
        drop(looked);
        let ignored = self.ignored_in(path, tracked, rules)?;
        let mut looked = self.looked.borrow_mut();
        let beneath = &mut looked.get_or_insert_default().beneath;
        beneath.insert(path.clone(), ignored.clone());
        Ok(ignored)
    }

    fn ignored_in<'r>(
        &'r self,
        path: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'r>,
    ) -> Res<Option<Vec<BString>>> {
        let (files, hollow) = self.beneath(path)?;
        // a control directory that holds no file is one all the same
        let control = |dir: &BString| dir.split(|b| *b == b'/').any(names_control_directory);
        if hollow.iter().any(control) {
            return Ok(None);
        }
        let mut ignored = Vec::new();
        for found in files {
            if tracked(&found) {
                continue;
            }
            match self.found(&found, tracked, rules)? {
                Found::Tracked => {}
                Found::Untracked => return Ok(None),
                Found::Ignored => ignored.push(found),
            }
        }
        Ok(Some(ignored))
    }

    /// [`ignored_beneath`](Self::ignored_beneath), refused where the
    /// directory holds an untracked file that is not ignored.
    pub(in crate::native) fn ignored_in_the_way<'r>(
        &'r self,
        path: &BString,
        tracked: &dyn Fn(&[u8]) -> bool,
        rules: &mut Rules<'r>,
    ) -> Res<Vec<BString>> {
        let ignored = self.ignored_beneath(path, tracked, rules)?;
        ignored.ok_or_else(|| holds_untracked(path))
    }

    /// What nothing tracks that stands where the checkout from `old` to
    /// `target` brings a path.
    pub(super) fn standing_of(
        &self,
        old: &[WorkEntry],
        target: &[WorkEntry],
        tracked: &dyn Fn(&[u8]) -> bool,
    ) -> Res<Standing> {
        let (same, stays) = (super::unchanged(old, target), super::by_path(target));
        let leaving = old.iter().map(|e| &e.path);
        let leaving: Vec<&BString> = leaving.filter(|p| !stays.contains(p)).collect();
        // a submodule comes where its directory is, whatever that holds
        let in_place =
            |e: &&WorkEntry| e.mode == 0o160000 && self.abs(&e.path).is_ok_and(|at| at.is_dir());
        let come = target.iter().filter(|e| !same.contains(e.path.as_slice()));
        let come = come.filter(|e| !in_place(e)).map(|e| &e.path);
        self.standing_where(come, tracked, &leaving)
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
        let looked = self.looked.borrow();
        if let Some((came, left, standing)) = looked.as_ref().and_then(|l| l.asked.as_ref())
            && (came, left) == (&come, &leaving)
        {
            return Ok(standing.clone());
        }
        drop(looked);
        let standing = self.look_where(&come, tracked, &leaving)?;
        let mut looked = self.looked.borrow_mut();
        looked.get_or_insert_default().asked = Some((come, leaving, standing.clone()));
        Ok(standing)
    }

    fn look_where(
        &self,
        come: &[BString],
        tracked: &dyn Fn(&[u8]) -> bool,
        leaving: &[BString],
    ) -> Res<Standing> {
        let mut rules = self.rules();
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
            if standing.knows(&at) {
                continue;
            }
            let there = match self.abs(&at)?.symlink_metadata() {
                Ok(m) if m.is_dir() => There::Directory {
                    keeps: self.ignored_beneath(&at, tracked, &mut rules)?.is_none(),
                },
                Ok(_) if !above && self.respells(&at, leaving.iter())? => There::Free,
                Ok(_) => There::File(self.found(&at, tracked, &mut rules)?),
                Err(_) => There::Free,
            };
            standing.sort(at, above, there);
        }
        Ok(standing)
    }
}
