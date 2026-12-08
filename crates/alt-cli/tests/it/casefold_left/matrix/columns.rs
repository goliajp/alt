//! The columns: every way a command comes to write the working tree or
//! the index, each on a history where it brings what comes beside the
//! tracked path, or where nothing comes and it writes all the same.

use std::process::Output;

use super::history::{self as on, Hist};
use super::lay::{COMES, Comes, GROUNDS, Ground, Lay};
use super::{Cell, Made, Tier};

mod begun;
mod tables;

pub(super) use tables::*;

/// One way a command comes to write.
pub(super) struct Column {
    pub(super) name: &'static str,
    kinds: &'static [Comes],
    grounds: &'static [Ground],
    pub(super) history: fn(&Hist),
    /// the branch the store is at
    pub(super) at: &'static str,
    /// what is done in the store before the row is put
    pub(super) before: fn(&Cell) -> Made,
    /// what a hand does once the row is put
    pub(super) then: fn(&Cell),
    command: Vec<&'static str>,
    by: fn(&Cell, &[&str]) -> Output,
    /// what the command may end with beside 1 where it says no: what
    /// git ends with where it says no to the same
    pub(super) also: Vec<i32>,
    /// whether the command brings what comes beside the tracked path,
    /// and so has nothing to do but say no
    pub(super) brings: bool,
    /// whether what nothing tracks is the command's to put away
    pub(super) puts_away: bool,
    /// whether the command is given of the store itself, and not in
    /// the tree of a parallel workspace
    of_store: bool,
    /// whether what it writes is another tree
    elsewhere: bool,
    /// whether it says no in its own words where the tracked path has
    /// its file
    pub(super) own_words: bool,
    /// whether what it begins from stops over a conflict, which the
    /// command then says no to where the two names are two
    pub(super) stops: bool,
}

/// What comes is made in the tree as a hand makes it, where it can be.
fn made(cell: &Cell) {
    cell.put_coming();
}

/// `c` is changed, and the change is not staged.
fn changed(cell: &Cell) {
    cell.write("c", "changed\n");
}

fn history(name: &str) -> fn(&Hist) {
    match name {
        "plain" => on::plain,
        "apart" => on::apart,
        "stopping" => on::stopping,
        "parted" => on::parted,
        "reverted" => on::reverted,
        "reverted_stopping" => on::reverted_stopping,
        "reverted_twice" => on::reverted_twice,
        "line" => on::line,
        "line_stopping" => on::line_stopping,
        "later" => on::later,
        "remerged_whole" => on::remerged_whole,
        "remerged_stopping" => on::remerged_stopping,
        "bisected" => on::bisected,
        "developed" => on::developed,
        "feature" => on::feature,
        "release" => on::release,
        "hotfix" => on::hotfix,
        "leaving" => on::leaving,
        "kept_apart" => on::kept_apart,
        _ => panic!("no history {name}"),
    }
}

fn before(name: &str) -> fn(&Cell) -> Made {
    match name {
        "merge_stopped" => begun::merge_stopped,
        "merge_settled" => begun::merge_settled,
        "pick_stopped" => begun::pick_stopped,
        "pick_settled" => begun::pick_settled,
        "revert_stopped" => begun::revert_stopped,
        "revert_settled" => begun::revert_settled,
        "revert_refused" => begun::revert_refused,
        "step_refused" => begun::step_refused,
        "step_settled" => begun::step_settled,
        "merge_again_refused" => begun::merge_again_refused,
        "onto_refused" => begun::onto_refused,
        "bisecting" => begun::bisecting,
        "flow" => begun::flow,
        "stashed" => begun::stashed,
        "committed" => begun::committed,
        "switched" => begun::switched,
        "cut_short" => begun::cut_short,
        "content_kept" => begun::content_kept,
        "content_served" => begun::content_served,
        _ => panic!("nothing is begun as {name}"),
    }
}

fn by(name: &str) -> fn(&Cell, &[&str]) -> Output {
    match name {
        "picking" => begun::picking,
        "of_what_waits" => begun::of_what_waits,
        "imported_again" => begun::imported_again,
        "cloned_again" => begun::cloned_again,
        "served" => begun::served,
        _ => panic!("no command is given by {name}"),
    }
}

impl Column {
    /// The column a line of a table tells of.
    fn of(line: &'static str) -> Column {
        let mut fields = line.split(" | ");
        let mut field = || fields.next().unwrap_or_default().trim();
        let (name, on, command, more) = (field(), field(), field(), field());
        let (on, at) = on.split_once(' ').unwrap_or_else(|| panic!("{line}"));
        let column = Column {
            name,
            kinds: &COMES,
            grounds: &GROUNDS,
            history: history(on),
            at,
            before: |_| Ok(()),
            then: |_| {},
            command: command.split(' ').collect(),
            by: |cell, command| cell.alt(command),
            also: Vec::new(),
            brings: true,
            puts_away: false,
            of_store: false,
            elsewhere: false,
            own_words: false,
            stops: false,
        };
        more.split_whitespace().fold(column, Column::with)
    }

    /// The column with what `word` says of it.
    fn with(mut self, word: &str) -> Column {
        let (word, of) = word.split_once('=').unwrap_or((word, ""));
        match (word, of) {
            ("free", _) => self.brings = false,
            ("alone", _) => (self.kinds, self.brings) = (&[Comes::File], false),
            ("puts-away", _) => self.puts_away = true,
            ("store", _) => self.of_store = true,
            ("elsewhere", _) => self.elsewhere = true,
            ("own-words", _) => self.own_words = true,
            ("stops", _) => self.stops = true,
            ("also", codes) => {
                self.also = codes.split(',').map(|c| c.parse().unwrap()).collect();
            }
            ("after", name) => self.before = before(name),
            ("by", name) => self.by = by(name),
            ("then", "made") => self.then = made,
            ("then", "changed") => self.then = changed,
            ("kinds", "hand") => self.kinds = &[Comes::File, Comes::Beneath, Comes::Link],
            ("kinds", "files") => self.kinds = &[Comes::File, Comes::Beneath],
            ("kinds", "file") => self.kinds = &[Comes::File],
            ("kinds", "link") => self.kinds = &[Comes::Link],
            ("grounds", "file") => self.grounds = &[Ground::File],
            ("grounds", "files") => self.grounds = &[Ground::File, Ground::Within],
            _ => panic!("a column is not '{word}={of}'"),
        }
        self
    }

    /// The lays of its cells in `tier`: where a directory is marked,
    /// those of the tracked path in that directory alone.
    pub(super) fn lays(&self, tier: Tier) -> Vec<Lay> {
        let marked = matches!(tier, Tier::WithinOne | Tier::WithinTwo);
        let mut lays = Vec::new();
        if (tier == Tier::Beside && self.of_store) || (tier != Tier::Whole && self.elsewhere) {
            return lays;
        }
        for comes in self.kinds {
            let of = |ground: &Ground| Lay {
                ground: *ground,
                comes: *comes,
            };
            let grounds = self.grounds.iter();
            lays.extend(grounds.filter(|g| !marked || **g == Ground::Within).map(of));
        }
        lays
    }

    pub(super) fn run(&self, cell: &Cell) -> Output {
        (self.by)(cell, &self.command)
    }
}

/// The columns of `table`.
pub(super) fn columns(table: &'static str) -> Vec<Column> {
    let lines = table.lines().filter(|line| !line.trim().is_empty());
    lines.map(Column::of).collect()
}
