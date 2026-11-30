//! The store one column is run in, and the tree the command is given in.

use std::path::{Path, PathBuf};
use std::process::Output;

use alt_os::temp::TempDir;

use super::super::spelt::{Tier, spell, tier};
use super::columns::Column;
use super::history::{self, Hist};
use super::lay::{Comes, Row};
use super::seen::{self, Tree};
use super::{Made, told};
use crate::like_git::{alt, ok};

/// A store a column is run in: its history imported, and brought to
/// where the command of the column is given.
pub(super) struct Cell<'h> {
    pub(super) hist: &'h Hist,
    pub(super) held: TempDir,
    /// the tree the command is given in
    pub(super) repo: PathBuf,
    pub(super) store: PathBuf,
    /// the directory of the store the workspace keeps what is its own in
    pub(super) own: PathBuf,
    /// what holds the tree of a parallel workspace
    pub(super) beside: Option<TempDir>,
}

impl<'h> Cell<'h> {
    pub(super) fn make(hist: &'h Hist, column: &Column) -> Result<(Self, Tree), String> {
        let (held, store) = hist.source.imported(column.at);
        let mut cell = Cell {
            hist,
            held,
            repo: store.clone(),
            own: store.join(".alt"),
            store,
            beside: None,
        };
        match tier() {
            Tier::Whole => {}
            Tier::WithinOne => cell.mark_within(true),
            Tier::WithinTwo => cell.mark_within(false),
            Tier::Beside => cell.work_beside(column.at)?,
        }
        (column.before)(&cell)?;
        let tree = seen::walk(&cell.repo);
        Ok((cell, tree))
    }

    /// Has the directory `d` of the tree fold case for itself, or not,
    /// whatever the root does: made anew, marked, and given its files.
    pub(super) fn mark_within(&self, folds: bool) {
        let (dir, was) = (self.repo.join("d"), self.repo.join("d.was"));
        std::fs::rename(&dir, &was).unwrap();
        std::fs::create_dir(&dir).unwrap();
        super::super::spelt::mark(&dir, folds);
        for entry in std::fs::read_dir(&was).unwrap() {
            let entry = entry.unwrap();
            std::fs::rename(entry.path(), dir.join(entry.file_name())).unwrap();
        }
        std::fs::remove_dir(&was).unwrap();
    }

    /// Leaves the tree of the store on a branch of its own, and has the
    /// command given in a parallel workspace at `branch`, whose tree is
    /// where the two names are one.
    pub(super) fn work_beside(&mut self, branch: &str) -> Made {
        self.does(&["switch", "-c", "aside"])?;
        let beside = alt_os::temp::tempdir_in(crate::casefold::place()).unwrap();
        let tree = beside.path().join("w");
        self.does(&["workspace", "add", "wb", tree.to_str().unwrap(), branch])?;
        self.own = self.store.join(".alt/workspaces/wb");
        (self.repo, self.beside) = (tree, Some(beside));
        Ok(())
    }

    /// A word of a command: `@` is the path that comes, `@A` the name
    /// that comes where the tracked path is, `@a` the tracked path,
    /// `@held` a place beside the store; any other is spelled for now.
    pub(super) fn word(&self, word: &str) -> String {
        match word {
            "@" => spell(&self.hist.lay.coming()),
            "@A" => spell(&self.hist.lay.coming_at()),
            "@a" => spell(&self.hist.lay.tracked()),
            "@held" => self.held.path().join("beside").display().to_string(),
            word => spell(word),
        }
    }

    pub(super) fn words(&self, args: &[&str]) -> Vec<String> {
        args.iter().map(|word| self.word(word)).collect()
    }

    pub(super) fn alt(&self, args: &[&str]) -> Output {
        let words = self.words(args);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        alt(&self.repo, &words)
    }

    /// The command of what a cell begins from, which ends with `code`.
    pub(super) fn ends(&self, args: &[&str], code: i32) -> Made {
        let out = self.alt(args);
        match out.status.code() == Some(code) {
            true => Ok(()),
            false => Err(format!("{args:?}: {}", told(&out))),
        }
    }

    pub(super) fn does(&self, args: &[&str]) -> Made {
        self.ends(args, 0)
    }

    /// A command that stops over a conflict, or at a step it refuses.
    pub(super) fn stops(&self, args: &[&str]) -> Made {
        self.ends(args, 1)
    }

    pub(super) fn write(&self, name: &str, content: &str) {
        std::fs::write(self.repo.join(spell(name)), content).unwrap();
    }

    /// Where the tracked path has its file.
    pub(super) fn at(&self) -> PathBuf {
        self.repo.join(self.word("@a"))
    }

    /// What git says of the index of the store, or does to it.
    pub(super) fn index_by_git(&self, args: &[&str]) -> Vec<String> {
        let mut git = alt_testutil::git_command();
        git.current_dir(self.hist.source.path()).args(args);
        git.env("GIT_INDEX_FILE", self.own.join("index"));
        let said = ok(git.output().unwrap());
        let entries = said.split('\0').filter(|entry| !entry.is_empty());
        entries.map(str::to_owned).collect()
    }

    /// Makes in the tree what the column brings, as a hand would;
    /// whether it could be made where things are as the row left them.
    pub(super) fn put_coming(&self) -> bool {
        let lay = self.hist.lay;
        let at = self.repo.join(spell(&lay.coming_at()));
        let made = match lay.comes {
            Comes::File => std::fs::write(&at, "other\n"),
            Comes::Beneath => {
                std::fs::create_dir_all(&at).and_then(|()| std::fs::write(at.join("x"), "other\n"))
            }
            Comes::Link => std::os::unix::fs::symlink("elsewhere", &at),
            Comes::Submodule => {
                let free = at.symlink_metadata().is_err() && at.parent().is_some_and(Path::is_dir);
                return free && !history::submodule(&at).is_empty();
            }
        };
        made.is_ok()
    }

    /// Takes away what `row` put; whether the tree is then as `ready`.
    pub(super) fn back(&self, row: Row, ready: &Tree) -> bool {
        row.take_away(self);
        seen::walk(&self.repo) == *ready
    }
}
