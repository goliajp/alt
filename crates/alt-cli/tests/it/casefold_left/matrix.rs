//! Every command that writes the working tree or the index, set against
//! every thing that may be where a tracked path has its file, on a file
//! system that takes a name the command brings for the name of that
//! path. Each meeting is held to the same: the command says no and has
//! changed nothing, or it goes through and leaves a store in which no
//! two paths of the index are one file, nothing untracked is lost, and
//! the tracked path has nothing but its own.

use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::Mutex;

use alt_os::temp::TempDir;

use super::spelt::{each, folds_case, spell};
use crate::like_git::{alt, ok};

mod columns;
mod history;
mod lay;
mod seen;

use columns::Column;
use history::Hist;
use lay::{Comes, Row};
use seen::{Seen, Tree};

/// Whether what a cell begins from could be made.
type Made = Result<(), String>;

/// A store a column is run in: its history imported, and brought to
/// where the command of the column is given.
struct Cell<'h> {
    hist: &'h Hist,
    held: TempDir,
    repo: PathBuf,
}

impl<'h> Cell<'h> {
    fn make(hist: &'h Hist, column: &Column) -> Result<(Self, Tree), String> {
        let (held, repo) = hist.source.imported(column.at);
        let cell = Cell { hist, held, repo };
        (column.before)(&cell)?;
        let tree = seen::walk(&cell.repo);
        Ok((cell, tree))
    }

    /// A word of a command: `@` is the path that comes, `@a` the
    /// tracked path, `@held` a place beside the store; any other is
    /// spelled for now.
    fn word(&self, word: &str) -> String {
        match word {
            "@" => spell(&self.hist.lay.coming()),
            "@a" => spell(&self.hist.lay.tracked()),
            "@held" => self.held.path().join("beside").display().to_string(),
            word => spell(word),
        }
    }

    fn words(&self, args: &[&str]) -> Vec<String> {
        args.iter().map(|word| self.word(word)).collect()
    }

    fn alt(&self, args: &[&str]) -> Output {
        let words = self.words(args);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        alt(&self.repo, &words)
    }

    /// The command of what a cell begins from, which ends with `code`.
    fn ends(&self, args: &[&str], code: i32) -> Made {
        let out = self.alt(args);
        match out.status.code() == Some(code) {
            true => Ok(()),
            false => Err(format!("{args:?}: {}", told(&out))),
        }
    }

    fn does(&self, args: &[&str]) -> Made {
        self.ends(args, 0)
    }

    /// A command that stops over a conflict, or at a step it refuses.
    fn stops(&self, args: &[&str]) -> Made {
        self.ends(args, 1)
    }

    fn write(&self, name: &str, content: &str) {
        std::fs::write(self.repo.join(spell(name)), content).unwrap();
    }

    /// Where the tracked path has its file.
    fn at(&self) -> PathBuf {
        self.repo.join(self.word("@a"))
    }

    /// What git says of the index of the store, or does to it.
    fn index_by_git(&self, args: &[&str]) -> Vec<String> {
        let mut git = alt_testutil::git_command();
        git.current_dir(self.hist.source.path()).args(args);
        git.env("GIT_INDEX_FILE", self.repo.join(".alt/index"));
        let said = ok(git.output().unwrap());
        let entries = said.split('\0').filter(|entry| !entry.is_empty());
        entries.map(str::to_owned).collect()
    }

    /// Makes in the tree what the column brings, as a hand would;
    /// whether it could be made where things are as the row left them.
    fn put_coming(&self) -> bool {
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
    fn back(&self, row: Row, ready: &Tree) -> bool {
        row.take_away(self);
        seen::walk(&self.repo) == *ready
    }
}

/// How a command ended, and the first line it said.
fn told(out: &Output) -> String {
    let said = String::from_utf8_lossy(&out.stderr);
    let first = said.lines().next().unwrap_or_default();
    format!("{:?}: {first}", out.status.code())
}

/// Runs the command of `column` where `row` is put in `cell`: whether
/// nothing changed, and what became of the cell. One that begins with
/// `FAIL` breaks what holds of every cell.
fn met(column: &Column, cell: &Cell, row: Row) -> (bool, String) {
    row.put(cell);
    (column.then)(cell);
    let before = Seen::of(cell);
    let out = column.run(cell);
    let after = Seen::of(cell);
    let code = out.status.code();
    let allowed = |code: i32| code == 1 || column.also.contains(&code);
    if before == after {
        let kept = match code {
            Some(0) if !column.brings => "nothing done".to_owned(),
            Some(code) if allowed(code) => format!("refused, {code}"),
            _ => format!("FAIL nothing changed, and it ended with {}", told(&out)),
        };
        return (true, kept);
    }
    let changed = before.differs(&after);
    let free = !column.brings && code.is_some_and(|code| code == 0 || allowed(code));
    let broken = match free {
        true => seen::broken(cell, column.puts_away, &before, &after),
        false => Some(format!("changed {changed}")),
    };
    let done = match broken {
        Some(why) => format!("FAIL {why}; it ended with {}", told(&out)),
        None => format!("done, {}", code.unwrap_or_default()),
    };
    (false, done)
}

/// Runs every cell of `columns` for the names and the place of now,
/// and adds to `failed` those that break what holds of every cell.
fn run(columns: &[Column], failed: &Mutex<Vec<String>>) {
    let place = match folds_case() {
        true => "case folded",
        false => "case told apart",
    };
    for column in columns {
        for lay in column.lays() {
            let hist = Hist::new(lay);
            (column.history)(&hist);
            let mut ready = None;
            for row in lay.ground.rows() {
                let made = ready.take().map_or_else(|| Cell::make(&hist, column), Ok);
                let outcome = match made {
                    Err(why) => format!("FAIL not made: {why}"),
                    Ok((cell, tree)) => {
                        let (kept, outcome) = met(column, &cell, *row);
                        if kept && cell.back(*row, &tree) {
                            ready = Some((cell, tree));
                        }
                        outcome
                    }
                };
                let names = format!("{}, {}", spell("a"), spell("A"));
                let cell = format!(
                    "{names} | {place} | {} | {:?} | {row:?}",
                    column.name, lay.comes
                );
                eprintln!("cell | {cell} | {outcome}");
                if outcome.starts_with("FAIL") {
                    failed.lock().unwrap().push(format!("{cell} | {outcome}"));
                }
            }
        }
    }
}

/// Runs the cells of the columns of `table` for each pair of names and
/// each place, a few columns at a time.
fn all(table: &'static str) {
    let columns = columns::columns(table);
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|at_once| {
        for some in columns.chunks(columns.len().div_ceil(4)) {
            at_once.spawn(|| each(|| run(some, &failed)));
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(
        failed.is_empty(),
        "{} cells:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_checkout_meets_whatever_is_where_a_tracked_path_has_its_file() {
    all(columns::CHECKOUTS);
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_rebase_meets_whatever_is_where_a_tracked_path_has_its_file() {
    all(columns::REBASES);
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_bisection_or_a_topic_meets_whatever_is_where_a_tracked_path_has_its_file() {
    all(columns::TOPICS);
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn an_edit_meets_whatever_is_where_a_tracked_path_has_its_file() {
    all(columns::EDITS);
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_command_given_up_or_gone_on_with_meets_whatever_is_where_a_tracked_path_has_its_file() {
    all(columns::RESUMED);
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn what_else_writes_meets_whatever_is_where_a_tracked_path_has_its_file() {
    all(columns::OTHERS);
}
