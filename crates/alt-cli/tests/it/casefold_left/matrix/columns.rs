//! The columns: every way a command comes to write the working tree or
//! the index, each on a history where it brings what comes beside the
//! tracked path, or where nothing comes and it writes all the same.

use std::process::Output;

use super::history::{self as on, Hist};
use super::lay::{COMES, Comes, GROUNDS, Ground, Lay};
use super::{Cell, Made};

mod begun;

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
}

/// A table of columns, one to a line: its name, the history it is run
/// on and the branch the store is at, the command, and what else holds
/// of it. `free`: the command may go through, and what it leaves is
/// held to what holds of every store. `alone`: nothing comes by it, and
/// it is run for one kind alone. `also`: what it may end with beside 1.
/// `after`: what is done before the row is put. `then`: what a hand
/// does once it is. `by`: how the command is given. `kinds`, `grounds`:
/// the cells it has.
pub(super) const CHECKOUTS: &str = "
switch | plain main | switch both
switch -c | plain main | switch -c new both
checkout <branch> | plain main | checkout both
checkout -b | plain main | checkout -b new both
merge, fast-forward | plain main | merge both
merge --no-ff | plain main | merge --no-ff both | also=2
merge, a commit | apart main | merge both | also=2
merge that stops | stopping main | merge both | also=2
cherry-pick | plain main | cherry-pick both | also=128
cherry-pick that stops | stopping main | cherry-pick both | also=128
revert | reverted had | revert --no-edit HEAD | also=128
revert that stops | reverted_stopping had | revert --no-edit HEAD~1 | also=128
revert of two | reverted_twice had | revert --no-edit HEAD HEAD~1 | free also=128
revert --continue, a commit refused | reverted_twice had | revert --continue | after=revert_refused also=128
revert --skip, a commit refused | reverted_twice had | revert --skip | after=revert_refused free also=128
";

pub(super) const REBASES: &str = "
rebase, where it begins | plain work | rebase both
rebase, a step | line line | rebase main | free
rebase --continue, a step refused | line line | rebase --continue | after=step_refused
rebase --skip, a step refused | line line | rebase --skip | after=step_refused free
rebase --abort, a step refused | line line | rebase --abort | after=step_refused free
rebase --quit, a step refused | line line | rebase --quit | after=step_refused free
rebase, a step that stops | line_stopping line | rebase main | free
rebase --continue, a step that stops refused | line_stopping line | rebase --continue | after=step_refused
rebase --skip, to a step that brings | later line | rebase --skip | after=step_refused free
rebase --continue, to a step that brings | later line | rebase --continue | after=step_settled free
rebase --abort, stopped | later line | rebase --abort | after=step_refused alone
rebase -i, onto a commit | plain work | rebase -i main | by=picking free
rebase --continue, onto a commit refused | plain work | rebase --continue | after=onto_refused
rebase --rebase-merges | remerged_whole joined | rebase --rebase-merges main | free
rebase --rebase-merges, a merge that stops | remerged_stopping joined | rebase --rebase-merges main | free
rebase --continue, a merge refused | remerged_whole joined | rebase --continue | after=merge_again_refused
";

pub(super) const TOPICS: &str = "
bisect start | bisected old | bisect start main main~5
bisect good | bisected old | bisect good | after=bisecting
bisect skip | bisected old | bisect skip | after=bisecting free
bisect bad | bisected old | bisect bad | after=bisecting free
bisect reset | bisected old | bisect reset | after=bisecting alone
flow feature start | developed main | flow feature start new
flow release start | developed main | flow release start new
flow hotfix start | developed main | flow hotfix start new | free
flow feature finish | feature main | flow feature finish both | after=flow also=2
flow feature finish, onto develop | leaving feature/plain | flow feature finish plain | after=flow also=2
flow release finish | release main | flow release finish 1.0 | after=flow also=2
flow hotfix finish | hotfix main | flow hotfix finish 1.0 | after=flow also=2
";

pub(super) const EDITS: &str = "
restore --source | plain main | restore --source both -- @
restore --source --staged --worktree | plain main | restore --source both --staged --worktree -- @
restore --staged --source | plain main | restore --staged --source both -- @
checkout <commit> -- <path> | plain main | checkout both -- @
reset --hard <commit> | plain main | reset --hard both
reset <commit> | plain main | reset both
reset <commit> -- <path> | plain main | reset both -- @
restore, the tracked path | plain main | restore -- @a | alone
checkout --, the tracked path | plain main | checkout -- @a | alone
reset --hard | plain main | reset --hard | alone
stash pop | plain bare | stash pop | after=stashed kinds=hand
stash apply | plain bare | stash apply | after=stashed kinds=hand
stash pop --index | plain bare | stash pop --index | after=stashed kinds=hand
stash | plain main | stash | alone
stash -u | plain main | stash -u | alone puts-away
mv | plain main | mv c @ | kinds=files also=128
mv, a link | plain main | mv l @ | kinds=link also=128
rm | plain main | rm c | alone
rm --cached | plain main | rm --cached c | alone
add <path> | plain main | add @ | then=made free also=128
add -A | plain main | add -A | then=made free
";

pub(super) const RESUMED: &str = "
merge --abort | parted main | merge --abort | after=merge_stopped alone
merge --quit | parted main | merge --quit | after=merge_stopped alone
merge --continue | parted main | merge --continue | after=merge_settled alone
cherry-pick --abort | parted main | cherry-pick --abort | after=pick_stopped alone
cherry-pick --skip | parted main | cherry-pick --skip | after=pick_stopped alone
cherry-pick --quit | parted main | cherry-pick --quit | after=pick_stopped alone
cherry-pick --continue | parted main | cherry-pick --continue | after=pick_settled alone
revert --abort | parted main | revert --abort | after=revert_stopped alone
revert --skip | parted main | revert --skip | after=revert_stopped alone
revert --quit | parted main | revert --quit | after=revert_stopped alone
revert --continue | parted main | revert --continue | after=revert_settled alone
undo, a commit | plain main | undo | after=committed alone
undo, a switch | plain main | undo | after=switched alone
operation recover | plain main | operation recover | after=cut_short by=of_what_waits alone
lfs import | kept_apart main | lfs import @held | after=content_kept alone grounds=files
";

pub(super) const OTHERS: &str = "
workspace add | plain main | workspace add ws @held both
import, where a store is | plain main | import | by=imported_again alone
clone, where a store is | plain main | clone | by=cloned_again alone also=128
switch, by the daemon | plain main | switch both | by=served
merge, by the daemon | plain main | merge both | by=served
restore --source, by the daemon | plain main | restore --source both -- @ | by=served
reset <commit>, by the daemon | plain main | reset both | by=served
merge that stops, by the daemon | stopping main | merge both | by=served grounds=file also=2
";

/// What comes is made in the tree as a hand makes it, where it can be.
fn made(cell: &Cell) {
    cell.put_coming();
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
            ("also", codes) => {
                self.also = codes.split(',').map(|c| c.parse().unwrap()).collect();
            }
            ("after", name) => self.before = before(name),
            ("by", name) => self.by = by(name),
            ("then", "made") => self.then = made,
            ("kinds", "hand") => self.kinds = &[Comes::File, Comes::Beneath, Comes::Link],
            ("kinds", "files") => self.kinds = &[Comes::File, Comes::Beneath],
            ("kinds", "link") => self.kinds = &[Comes::Link],
            ("grounds", "file") => self.grounds = &[Ground::File],
            ("grounds", "files") => self.grounds = &[Ground::File, Ground::Within],
            _ => panic!("a column is not '{word}={of}'"),
        }
        self
    }

    pub(super) fn lays(&self) -> Vec<Lay> {
        let mut lays = Vec::new();
        for comes in self.kinds {
            let of = |ground: &Ground| Lay {
                ground: *ground,
                comes: *comes,
            };
            lays.extend(self.grounds.iter().map(of));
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
