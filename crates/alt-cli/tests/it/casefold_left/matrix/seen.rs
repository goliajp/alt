//! What is seen of a store before a command and after it, and what
//! holds of a store any command has gone through.

use std::collections::BTreeSet;
use std::path::Path;

use super::Cell;
use crate::like_git::alt;

/// Every name of a tree with what is there: `/` for a directory, where
/// a link leads, or what a file holds.
pub(super) type Tree = Vec<(String, String)>;

/// The refs, the index, what tells of a command under way, and the
/// working tree.
#[derive(PartialEq, Eq, Clone, Debug)]
pub(super) struct Seen {
    refs: String,
    index: Vec<String>,
    state: Vec<(String, Vec<u8>)>,
    pub(super) tree: Tree,
}

/// What a tree tells of a repository beneath it, which it does not go into.
const REPOSITORY: &str = "(a repository)";

/// What is at `at`, which is: as a tree tells it.
fn what(at: &Path) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let found = at.symlink_metadata().ok()?;
    if found.is_dir() {
        return Some("/".to_owned());
    }
    if found.file_type().is_symlink() {
        return Some(format!("-> {}", std::fs::read_link(at).ok()?.display()));
    }
    // every byte of it: what is no text is told byte by byte
    let content = match String::from_utf8(std::fs::read(at).ok()?) {
        Ok(text) => text,
        Err(bytes) => format!("(bytes) {:02x?}", bytes.into_bytes()),
    };
    Some(match found.permissions().mode() & 0o100 {
        0 => content,
        _ => format!("(executable) {content}"),
    })
}

/// The tree at `root`, each name as its directory lists it; the control
/// directory left out, and a repository beneath told of and not gone into.
pub(super) fn walk(root: &Path) -> Tree {
    let mut found = Vec::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap();
            if name == ".alt" && dir == root {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            if name == ".git" || name == ".alt" {
                found.push((rel, REPOSITORY.to_owned()));
                continue;
            }
            let there = what(&path).unwrap();
            if there == "/" {
                stack.push(path);
            }
            found.push((rel, there));
        }
    }
    found.sort();
    found
}

/// The names in the directory `dir`, but `left_out`, as bytes.
fn listed(dir: &Path, left_out: &str) -> Vec<u8> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let names = entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned());
    let mut names: Vec<String> = names.filter(|name| name != left_out).collect();
    names.sort();
    names.join("\n").into_bytes()
}

/// What the control directory tells of a command under way: the files
/// such commands keep there, the operations to recover, the workspaces,
/// and the directory names are asked in.
fn state(control: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(control).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
            found.push((name, std::fs::read(&path).unwrap_or_default()));
        } else if ["recovery", "workspaces", "names-asked", "names-asked.in"]
            .contains(&name.as_str())
        {
            found.push((name, listed(&path, "objects")));
        }
    }
    found.sort();
    found
}

impl Seen {
    pub(super) fn of(cell: &Cell) -> Seen {
        let said = |args: &[&str]| {
            let out = alt(&cell.repo, args);
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let control = &cell.own;
        let log = cell.store.join(".alt/oplog/log");
        let log = std::fs::metadata(log).map(|log| log.len());
        Seen {
            refs: format!(
                "{}{}{}",
                said(&["branch"]),
                said(&["rev-parse", "HEAD"]),
                log.unwrap_or_default()
            ),
            index: cell.index_by_git(&["ls-files", "-s", "-t", "-z"]),
            state: state(control),
            tree: walk(&cell.repo),
        }
    }

    /// The paths of the index.
    pub(super) fn paths(&self) -> BTreeSet<&str> {
        let paths = self.index.iter().filter_map(|entry| entry.split_once('\t'));
        paths.map(|(_, path)| path).collect()
    }

    /// Which parts are not as in `other`.
    pub(super) fn differs(&self, other: &Seen) -> String {
        let names = |state: &Vec<(String, Vec<u8>)>, than: &Vec<(String, Vec<u8>)>| {
            let differ = state.iter().filter(|kept| !than.contains(kept));
            differ.map(|(name, _)| name.clone()).collect::<Vec<_>>()
        };
        let mut under_way = names(&self.state, &other.state);
        under_way.extend(names(&other.state, &self.state));
        under_way.dedup();
        let parts = [
            (
                "the refs or the log of operations".to_owned(),
                self.refs != other.refs,
            ),
            ("the index".to_owned(), self.index != other.index),
            (
                format!("what is under way ({})", under_way.join(" ")),
                self.state != other.state,
            ),
            ("the files".to_owned(), self.tree != other.tree),
        ];
        let differ = parts.iter().filter(|(_, differs)| *differs);
        differ
            .map(|(part, _)| part.clone())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The first of `paths` that cannot stand beside those before it in one
/// tree here: it is the file of another, or a file where another needs
/// a directory.
fn meets(paths: &BTreeSet<&str>) -> Option<String> {
    let held = alt_os::temp::tempdir_in(super::super::spelt::place_of_tracked()).unwrap();
    for path in paths {
        let at = held.path().join(path);
        let above = at.parent().unwrap();
        let made = std::fs::create_dir_all(above).is_ok()
            && at.symlink_metadata().is_err()
            && std::fs::write(&at, "").is_ok();
        if !made {
            return Some((*path).to_owned());
        }
    }
    None
}

/// The entries of `tree` at `path` and beneath it.
fn beneath<'t>(tree: &'t Tree, path: &str) -> Vec<&'t (String, String)> {
    let within = |name: &str| {
        name.strip_prefix(path)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    tree.iter().filter(|(name, _)| within(name)).collect()
}

/// Why the store of `cell`, which a command changed from `before` to
/// `after`, is not one a command may leave; `None` where it is. No two
/// paths of the index are one file or meet as a file and a directory;
/// what nothing tracked is as it was; the tracked path, where it stays,
/// has what it had or what is its own; and nothing waits to be finished.
pub(super) fn broken(cell: &Cell, puts_away: bool, before: &Seen, after: &Seen) -> Option<String> {
    let paths = after.paths();
    if let Some(path) = meets(&paths) {
        return Some(format!(
            "the index has '{path}', which meets another of its paths here"
        ));
    }
    let tracked = before.paths();
    for (name, content) in &before.tree {
        let kept = content == "/" || name.ends_with(".ign") || tracked.contains(name.as_str());
        let there = what(&cell.repo.join(name));
        let as_it_was = match content == REPOSITORY {
            true => there.is_some(),
            false => there.as_ref() == Some(content),
        };
        if !kept && !puts_away && !as_it_was {
            return Some(format!("'{name}', which nothing tracked, is not as it was"));
        }
    }
    let path = cell.word("@a");
    let own = what(&cell.at()).is_some_and(|there| cell.hist.owns(&there));
    if paths.contains(path.as_str())
        && beneath(&before.tree, &path) != beneath(&after.tree, &path)
        && !own
    {
        return Some(format!(
            "'{path}' stays, and has neither what it had nor what is its own"
        ));
    }
    let control = &cell.own;
    let waits =
        String::from_utf8_lossy(&alt(&cell.repo, &["operation", "pending"]).stdout).into_owned();
    let asked = ["names-asked", "names-asked.in"].map(|left| control.join(left).exists());
    if !waits.is_empty() || asked.contains(&true) {
        return Some(format!("something is left to finish: {waits}"));
    }
    None
}
