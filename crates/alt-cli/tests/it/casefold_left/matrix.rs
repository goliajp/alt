//! Every command that writes the working tree or the index, set against
//! every thing that may be where a tracked path has its file, on a file
//! system that takes a name the command brings for the name of that
//! path. Each meeting is held to the same: the command says no and has
//! changed nothing, or it goes through and leaves a store in which no
//! two paths of the index are one file, nothing untracked is lost, and
//! the tracked path has nothing but its own.

use std::process::Output;
use std::sync::Mutex;

use super::spelt::{Tier, each_tier, spell, tier};

mod cell;
mod columns;
mod history;
mod lay;
mod seen;

use cell::Cell;
use columns::Column;
use history::Hist;
use lay::Row;
use seen::Seen;

/// Whether what a cell begins from could be made.
type Made = Result<(), String>;

/// How a command ended, and the first line it said.
fn told(out: &Output) -> String {
    let said = String::from_utf8_lossy(&out.stderr);
    let first = said.lines().next().unwrap_or_default();
    format!("{:?}: {first}", out.status.code())
}

/// Whether what a command said names the tracked path and the name
/// that comes where it is, as a refusal over the two names does.
fn names_both(cell: &Cell, out: &Output) -> bool {
    let said = String::from_utf8_lossy(&out.stderr);
    let (tracked, comes) = (cell.word("@a"), cell.word("@A"));
    let coming = said.contains(&format!("'{comes}'")) || said.contains(&format!("'{comes}/"));
    let why = ["one file here", "one name here", "is the file of"];
    said.contains(&format!("'{tracked}'")) && coming && why.iter().any(|why| said.contains(why))
}

/// Whether the command of `column` comes to ask about the two names
/// where `row` is: the tracked path has what its commit gave it; or,
/// for a command that says no in words of its own to a file that is
/// there or to a directory that is not, the file of the tracked path
/// is gone and what comes is no path beneath its name.
fn asked(column: &Column, cell: &Cell, row: Row) -> bool {
    match column.own_words {
        true => row == Row::Gone && cell.hist.lay.comes != lay::Comes::Beneath,
        false => row.as_committed(),
    }
}

/// What a command that changed nothing and ended with `code` did, in
/// a column that `brings` what comes beside the tracked path or does
/// not. Where the two names are one, and the tracked path has what its
/// commit gave it, a column that brings is refused for the two names,
/// and says so. Where they are two, nothing is refused for them, and
/// what comes beside a tracked path that has what its commit gave it is
/// not refused at all.
fn kept(column: &Column, cell: &Cell, row: Row, out: &Output, brings: bool) -> String {
    let code = out.status.code();
    let allowed = |code: i32| code == 1 || column.also.contains(&code);
    let named = names_both(cell, out);
    match code {
        Some(0) if !brings => "nothing done".to_owned(),
        // a command that says no in words of its own may say so here too
        Some(_)
            if column.brings && !brings && (named || asked(column, cell, row) && !column.stops) =>
        {
            format!(
                "FAIL refused for two names that are two here: {}",
                told(out)
            )
        }
        Some(code) if allowed(code) && brings && asked(column, cell, row) && !named => {
            format!("FAIL refused, and not for the two names: {}", told(out))
        }
        Some(code) if allowed(code) => format!("refused, {code}"),
        _ => format!("FAIL nothing changed, and it ended with {}", told(out)),
    }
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
    // where the two names are two, what comes may come
    let brings = column.brings && tier() != Tier::WithinTwo;
    if before == after {
        return (true, kept(column, cell, row, &out, brings));
    }
    let changed = before.differs(&after);
    let free = !brings && code.is_some_and(|code| code == 0 || allowed(code));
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
    let folds = super::spelt::place() == crate::casefold::place();
    let place = match (tier(), folds) {
        (Tier::Whole, true) => "case folded".to_owned(),
        (Tier::Whole, false) => "case told apart".to_owned(),
        (tier, _) => format!("{tier:?}"),
    };
    for column in columns {
        for lay in column.lays(tier()) {
            let hist = Hist::new(lay);
            (column.history)(&hist);
            let mut ready = None;
            for row in lay.ground.rows(tier()) {
                let made = ready.take().map_or_else(|| Cell::make(&hist, column), Ok);
                let outcome = match made {
                    // a command that is to say no of the two names first says none
                    Err(_) if tier() == Tier::WithinTwo => {
                        "not made, the names being two".to_owned()
                    }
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
            at_once.spawn(|| each_tier(|| run(some, &failed)));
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
