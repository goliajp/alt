//! What is done in a store before the row is put: the command a column
//! goes on with or gives up is begun. And the commands that are given
//! otherwise than by their words alone.

use std::path::PathBuf;
use std::process::Output;

use super::super::{Cell, Made, told};
use crate::casefold_wider::cut;
use crate::like_git::alt_served;

/// Changes `c` as the one who settles a conflict in it does.
fn settle(cell: &Cell) -> Made {
    cell.write("c", "settled\n");
    cell.does(&["add", "c"])
}

pub(super) fn merge_stopped(cell: &Cell) -> Made {
    cell.stops(&["merge", "conf"])
}

pub(super) fn merge_settled(cell: &Cell) -> Made {
    merge_stopped(cell)?;
    settle(cell)
}

pub(super) fn pick_stopped(cell: &Cell) -> Made {
    cell.stops(&["cherry-pick", "conf"])
}

pub(super) fn pick_settled(cell: &Cell) -> Made {
    pick_stopped(cell)?;
    settle(cell)
}

pub(super) fn revert_stopped(cell: &Cell) -> Made {
    cell.stops(&["revert", "--no-edit", "HEAD~1"])
}

pub(super) fn revert_settled(cell: &Cell) -> Made {
    revert_stopped(cell)?;
    settle(cell)
}

/// Two reverts, the second of which brings what came and is refused.
pub(super) fn revert_refused(cell: &Cell) -> Made {
    cell.stops(&["revert", "--no-edit", "HEAD", "HEAD~1"])
}

/// A rebase whose first step is refused, or stops.
pub(super) fn step_refused(cell: &Cell) -> Made {
    cell.stops(&["rebase", "main"])
}

pub(super) fn step_settled(cell: &Cell) -> Made {
    step_refused(cell)?;
    settle(cell)
}

pub(super) fn merge_again_refused(cell: &Cell) -> Made {
    cell.stops(&["rebase", "--rebase-merges", "main"])
}

/// `command`, a rebase whose list is the one commit of `both`: it
/// stands on `main`, and is stepped onto.
pub(super) fn picking(cell: &Cell, command: &[&str]) -> Output {
    let both = cell.alt(&["rev-parse", "both"]);
    let both = String::from_utf8_lossy(&both.stdout).trim().to_owned();
    let editor = cell.held.path().join("editor");
    let list = format!("#!/bin/sh\nprintf 'pick {both}\\n' > \"$1\"\n");
    crate::write_program(&editor, &list);
    let mut alt = crate::alt_command();
    alt.current_dir(&cell.repo).env("ALT_NO_DAEMON", "1");
    alt.env("GIT_SEQUENCE_EDITOR", &editor).args(command);
    alt.output().unwrap()
}

pub(super) fn onto_refused(cell: &Cell) -> Made {
    let out = picking(cell, &["rebase", "-i", "main"]);
    match out.status.code() {
        Some(1) => Ok(()),
        _ => Err(format!("rebase -i: {}", told(&out))),
    }
}

/// A bisection that tests a commit without what comes, between commits
/// that bring it.
pub(super) fn bisecting(cell: &Cell) -> Made {
    cell.does(&["bisect", "start", "main", "old"])
}

pub(super) fn flow(cell: &Cell) -> Made {
    cell.does(&["flow", "init"])
}

/// What comes is made by hand where there is no tracked path, staged
/// and put away; the branch with the tracked path is switched to.
pub(super) fn stashed(cell: &Cell) -> Made {
    if !cell.put_coming() {
        return Err("what comes could not be made".to_owned());
    }
    cell.does(&["add", "@"])?;
    cell.does(&["stash"])?;
    cell.does(&["switch", "main"])
}

pub(super) fn committed(cell: &Cell) -> Made {
    cell.write("w", "w\n");
    cell.does(&["add", "w"])?;
    cell.does(&["commit", "-m", "w"])
}

pub(super) fn switched(cell: &Cell) -> Made {
    cell.does(&["switch", "work"])
}

/// A switch cut short as it writes its first file: an operation waits.
pub(super) fn cut_short(cell: &Cell) -> Made {
    let list = cell.held.path().join("points");
    let whole = cut(
        &cell.repo,
        &["switch", "work"],
        &format!("list:{}", list.display()),
    );
    let points = std::fs::read_to_string(&list).unwrap_or_default();
    let at = points
        .lines()
        .position(|point| point == "checkout-file:before");
    let (true, Some(at)) = (whole.status.success(), at) else {
        return Err(format!("no file is written by the switch: {points}"));
    };
    cell.does(&["switch", "main"])?;
    let killed = cut(&cell.repo, &["switch", "work"], &(at + 1).to_string());
    match killed.status.code() {
        None => Ok(()),
        code => Err(format!("the switch was not cut short: {code:?}")),
    }
}

/// The content the tracked path stands for is put beside the store,
/// where git-lfs keeps what it has.
pub(super) fn content_kept(cell: &Cell) -> Made {
    use super::super::history::KEPT_APART;
    let id = alt_lfs::Pointer::of(KEPT_APART.as_bytes()).oid;
    let dir = cell.held.path().join("beside/lfs/objects");
    let dir = dir.join(&id[..2]).join(&id[2..4]);
    let made =
        std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(&id), KEPT_APART));
    made.map_err(|e| format!("the content could not be kept: {e}"))
}

/// The content the tracked path stands for is served by the remote
/// `origin`, as a server of git-lfs serves it.
pub(super) fn content_served(cell: &Cell) -> Made {
    use super::super::history::KEPT_APART;
    let id = alt_lfs::Pointer::of(KEPT_APART.as_bytes()).oid;
    let kept = std::collections::HashMap::from([(id, KEPT_APART.as_bytes().to_vec())]);
    let url = crate::lfs::serve(kept);
    cell.does(&["remote", "add", "origin", &url])
}

/// `command` with the operation that waits named after it.
pub(super) fn of_what_waits(cell: &Cell, command: &[&str]) -> Output {
    let waits = cell.alt(&["operation", "pending"]);
    let waits = String::from_utf8_lossy(&waits.stdout).into_owned();
    let id = waits.lines().last().and_then(|line| line.split(' ').next());
    let mut words = command.to_vec();
    words.extend(id);
    cell.alt(&words)
}

/// An import of the source into the store, which is there.
pub(super) fn imported_again(cell: &Cell, _: &[&str]) -> Output {
    let at: PathBuf = cell.repo.clone();
    crate::like_git::alt(cell.hist.source.path(), &["import", at.to_str().unwrap()])
}

/// A clone of the source into the store, which is there.
pub(super) fn cloned_again(cell: &Cell, _: &[&str]) -> Output {
    let url = crate::wire_test_server::spawn(cell.hist.source.path().to_owned());
    let above = cell.repo.parent().unwrap();
    crate::like_git::alt(above, &["clone", &url, cell.repo.to_str().unwrap()])
}

/// `command` given to the daemon of the store.
pub(super) fn served(cell: &Cell, command: &[&str]) -> Output {
    let words = cell.words(command);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    alt_served(&cell.repo, &words)
}
